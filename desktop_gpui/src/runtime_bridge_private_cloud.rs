//! The private cloud.
use super::*;

impl RuntimeCliBridge {
    pub fn private_cloud_status(&self) -> io::Result<Value> {
        self.desktop_settings_command(&["private-cloud-get".into()])
    }

    pub fn private_cloud_set_origin(&self, origin: &str) -> io::Result<Value> {
        self.desktop_settings_command(&[
            "private-cloud-set-origin".into(),
            "--origin".into(),
            origin.into(),
        ])
    }

    pub fn private_cloud_set_enabled(
        &self,
        expected_origin: &str,
        enabled: bool,
    ) -> io::Result<Value> {
        self.desktop_settings_command(&[
            "private-cloud-set-enabled".into(),
            "--expected-origin".into(),
            expected_origin.into(),
            "--enabled".into(),
            enabled.to_string().into(),
        ])
    }

    pub fn private_cloud_sign_in(&self, provider: &str) -> io::Result<Value> {
        if !matches!(provider, "google" | "github") {
            return Err(io::Error::other("Unsupported sign-in provider"));
        }
        self.desktop_settings_command(&[
            "private-cloud-sign-in".into(),
            "--provider".into(),
            provider.into(),
        ])
    }

    pub fn private_cloud_sign_in_local(
        &self,
        expected_origin: &str,
        login: &str,
        password: &str,
    ) -> io::Result<Value> {
        // Never pass credentials through argv, environment or the command log.
        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct LocalSignIn<'a> {
            expected_origin: &'a str,
            login: &'a str,
            password: &'a str,
        }
        let mut input = serde_json::to_vec(&LocalSignIn {
            expected_origin,
            login,
            password,
        })
        .map_err(|_| io::Error::other("Invalid local sign-in input"))?;
        let result = self.desktop_settings_command_with_input(
            &["private-cloud-sign-in-local".into(), "--stdin".into()],
            Some(&input),
        );
        for byte in &mut input {
            unsafe { std::ptr::write_volatile(byte, 0) }
        }
        result
    }

    pub fn private_cloud_preferences(
        &self,
        action: &str,
        origin: &str,
        account: &str,
        operation: &Value,
    ) -> io::Result<Value> {
        if !matches!(
            action,
            "review"
                | "history"
                | "apply"
                | "retry"
                | "bots-review"
                | "bots-history"
                | "bots-apply"
                | "bots-retry"
        ) {
            return Err(io::Error::other("Unsupported preference action"));
        }
        let input = serde_json::to_vec(&serde_json::json!({
            "accountId":account,"expectedOrigin":origin,"operation":operation,
        }))
        .map_err(|_| io::Error::other("Invalid preference request"))?;
        if input.len() > 16384 {
            return Err(io::Error::other("Preference request too large"));
        }
        self.desktop_settings_command_with_input(
            &[
                "private-cloud-preferences".into(),
                "--action".into(),
                action.into(),
                "--stdin".into(),
            ],
            Some(&input),
        )
    }

    pub fn private_cloud_sign_out(&self) -> io::Result<Value> {
        self.desktop_settings_command(&["private-cloud-sign-out".into()])
    }

    pub fn private_cloud_cancel_sign_in(&self) -> io::Result<Value> {
        self.desktop_settings_command(&["private-cloud-cancel-sign-in".into()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_preference_cli_readback_requires_matching_action_and_safe_shape() {
        let review = serde_json::json!({"fingerprint":"a".repeat(64),"reviewStamp":"b".repeat(64),"headRevision":null,"sourceRevision":null,"pending":false,"differences":[
            {"path":"/desktop/settings/terminal/fontSize","local":16,"remote":null,"defaultChoice":"local"}
        ]});
        assert!(validate_private_preference_response("review", &review).is_ok());
        assert!(validate_private_preference_response("history", &review).is_err());
        assert!(
            validate_private_preference_response("review", &serde_json::json!({"values":{}}))
                .is_err()
        );
        let mut bad = review.clone();
        bad["differences"][0]["local"] = serde_json::json!("untrusted command");
        assert!(validate_private_preference_response("review", &bad).is_err());
        let mut bad = review.clone();
        bad["differences"][0]["path"] = serde_json::json!("/shared/agentProfiles/items/secret");
        assert!(validate_private_preference_response("review", &bad).is_err());
        let mut bad = review.clone();
        bad["reviewStamp"] = serde_json::json!("invalid");
        assert!(validate_private_preference_response("review", &bad).is_err());
        assert!(validate_private_preference_response(
            "history",
            &serde_json::json!({"revisions":[3,2,1]})
        )
        .is_ok());
        assert!(validate_private_preference_response(
            "history",
            &serde_json::json!({"revisions":[1,2]})
        )
        .is_err());
        assert!(validate_private_preference_response(
            "apply",
            &serde_json::json!({"localApplied":true,"pending":true})
        )
        .is_ok());
        assert!(validate_private_preference_response(
            "apply",
            &serde_json::json!({"pending":false})
        )
        .is_err());
        assert!(validate_private_preference_response(
            "retry",
            &serde_json::json!({"pending":false})
        )
        .is_ok());
        assert!(validate_private_preference_response(
            "retry",
            &serde_json::json!({"pending":true})
        )
        .is_err());
    }
}
