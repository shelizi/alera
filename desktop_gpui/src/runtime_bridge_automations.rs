//! Automations of the Host.
use super::*;

impl RuntimeCliBridge {
    pub fn automations(
        &self,
        operation: &str,
        id: Option<&str>,
        review: Option<&Value>,
        include_trashed: bool,
    ) -> io::Result<Value> {
        if !matches!(
            operation,
            "list" | "show" | "pause" | "pauseCancel" | "resume" | "approve" | "trash" | "restore"
        ) {
            return Err(io::Error::other("Invalid Automation operation"));
        }
        let mut args = vec![
            OsString::from("automations"),
            OsString::from("--operation"),
            OsString::from(operation),
        ];
        if let Some(id) = id {
            validate_catalog_identifier(id)?;
            args.push(OsString::from(format!("--id={id}")));
        }
        if let Some(review) = review {
            let revision = review["revision"]
                .as_i64()
                .filter(|v| *v >= 0)
                .ok_or_else(|| io::Error::other("Invalid reviewed revision"))?;
            let updated = review["updatedAt"]
                .as_str()
                .ok_or_else(|| io::Error::other("Invalid reviewed timestamp"))?;
            args.push(OsString::from(format!("--revision={revision}")));
            args.push(OsString::from(format!("--updated={updated}")));
        }
        if include_trashed {
            args.push(OsString::from("--include-trashed"));
        }
        self.desktop_settings_command(&args)
    }

    pub fn automation_policy_settings(
        &self,
        kind: &str,
        id: &str,
        request: Option<&Value>,
    ) -> io::Result<Value> {
        validate_catalog_identifier(id)?;
        let operation = match (kind, request.is_some()) {
            ("agent", false) => "agentPolicy",
            ("project", false) => "projectPolicy",
            ("agent", true) => "saveAgentPolicy",
            ("project", true) => "saveProjectPolicy",
            _ => return Err(io::Error::other("Invalid automation policy scope")),
        };
        let bytes = request.map(serde_json::to_vec).transpose()?;
        let response = self.desktop_settings_command_with_input(
            &[
                OsString::from("automations"),
                OsString::from("--operation"),
                OsString::from(operation),
                OsString::from(format!("--id={id}")),
            ],
            bytes.as_deref(),
        )?;
        if response["id"] != id || response["policyKind"] != kind {
            return Err(io::Error::other("Automation policy identity mismatch"));
        }
        if let Some(request) = request {
            if response["policy"] != request["policy"] {
                return Err(io::Error::other("Automation policy result not confirmed"));
            }
        }
        Ok(response)
    }

    pub fn automation_run_action(
        &self,
        operation: &str,
        id: &str,
        review: &Value,
    ) -> io::Result<Value> {
        if !matches!(operation, "cancelRun" | "resumeWaiting" | "extendWaiting") {
            return Err(io::Error::other("Invalid run control"));
        }
        validate_catalog_identifier(id)?;
        let run_id = review["id"]
            .as_str()
            .ok_or_else(|| io::Error::other("Missing run ID"))?;
        validate_catalog_identifier(run_id)?;
        let token = review["controlToken"]
            .as_str()
            .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(|| io::Error::other("Missing run review token"))?;
        let bytes = serde_json::to_vec(&serde_json::json!({"id":run_id,"controlToken":token}))?;
        self.desktop_settings_command_with_input(
            &[
                OsString::from("automations"),
                OsString::from("--operation"),
                OsString::from(operation),
                OsString::from(format!("--id={id}")),
            ],
            Some(&bytes),
        )
    }

    pub fn automation_transfer(
        &self,
        operation: &str,
        request: Option<&Value>,
    ) -> io::Result<Value> {
        if !matches!(operation, "export" | "inspectImport" | "import") {
            return Err(io::Error::other("Invalid automation transfer operation"));
        }
        let bytes = request.map(serde_json::to_vec).transpose()?;
        self.desktop_settings_command_with_input(
            &[
                OsString::from("automations"),
                OsString::from("--operation"),
                OsString::from(operation),
            ],
            bytes.as_deref(),
        )
    }

    pub fn run_automation_now(
        &self,
        id: &str,
        review: &Value,
        options: &Value,
    ) -> io::Result<Value> {
        validate_catalog_identifier(id)?;
        let revision = review["revision"]
            .as_i64()
            .ok_or_else(|| io::Error::other("Invalid automation revision"))?;
        let updated = review["updatedAt"]
            .as_str()
            .ok_or_else(|| io::Error::other("Invalid automation revision time"))?;
        let bytes = serde_json::to_vec(options)?;
        self.desktop_settings_command_with_input(
            &[
                OsString::from("automations"),
                OsString::from("--operation"),
                OsString::from("runNow"),
                OsString::from(format!("--id={id}")),
                OsString::from(format!("--revision={revision}")),
                OsString::from(format!("--updated={updated}")),
            ],
            Some(&bytes),
        )
    }

    pub fn save_automation(
        &self,
        id: Option<&str>,
        review: Option<&Value>,
        document: &Value,
    ) -> io::Result<Value> {
        let mut args = vec![
            OsString::from("automations"),
            OsString::from("--operation"),
            OsString::from("save"),
        ];
        if let Some(id) = id {
            validate_catalog_identifier(id)?;
            let review = review.ok_or_else(|| io::Error::other("Missing automation revision"))?;
            let revision = review["revision"]
                .as_i64()
                .ok_or_else(|| io::Error::other("Invalid automation revision"))?;
            let updated = review["updatedAt"]
                .as_str()
                .ok_or_else(|| io::Error::other("Invalid automation revision time"))?;
            args.extend([
                OsString::from(format!("--id={id}")),
                OsString::from(format!("--revision={revision}")),
                OsString::from(format!("--updated={updated}")),
            ]);
        }
        let bytes = serde_json::to_vec(document)?;
        self.desktop_settings_command_with_input(&args, Some(&bytes))
    }
}
