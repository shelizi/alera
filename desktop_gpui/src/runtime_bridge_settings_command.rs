//! The `alera settings` process behind the requests without an open connection.
use super::*;

impl RuntimeCliBridge {
    pub(super) fn desktop_settings_command(&self, args: &[OsString]) -> io::Result<Value> {
        self.desktop_settings_command_with_input(args, None)
    }

    pub(super) fn desktop_settings_command_with_input(
        &self,
        args: &[OsString],
        input: Option<&[u8]>,
    ) -> io::Result<Value> {
        if !self.runtime_dir.join("host.json").is_file()
            && !self.runtime_dir.join("runtime-host.json").is_file()
        {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "Classic Runtime Host is not running",
            ));
        }
        let mut command = windowless_command(&self.executable);
        command
            .arg("settings")
            .arg("--no-start")
            .arg("--json")
            .arg("--runtime-dir")
            .arg(&self.runtime_dir)
            .args(args)
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = command.spawn()?;
        if let Some(input) = input {
            if let Err(error) = child
                .stdin
                .take()
                .ok_or_else(|| io::Error::other("Settings CLI stdin missing"))
                .and_then(|mut pipe| pipe.write_all(input))
            {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        }
        let limit = if args.first().and_then(|arg| arg.to_str()) == Some("automations") {
            1024 * 1024
        } else if args.iter().any(|arg| arg == "--include-titles") {
            512 * 1024
        } else {
            MAX_RESPONSE_BYTES
        };
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("Settings CLI stdout missing"))?;
        let reader = thread::spawn(move || -> io::Result<Vec<u8>> {
            let mut bytes = Vec::new();
            stdout.take(limit + 1).read_to_end(&mut bytes)?;
            Ok(bytes)
        });
        let timeout = match args.first().and_then(|arg| arg.to_str()) {
            Some("skill-install") => Duration::from_secs(190),
            Some("shell-environment-reload") => Duration::from_secs(35),
            Some("private-cloud-sign-in-local") => Duration::from_secs(25),
            Some("private-cloud-preferences") => Duration::from_secs(70),
            Some("mobile-language-approval") => Duration::from_secs(30),
            _ => PROBE_TIMEOUT,
        };
        let status = match wait_with_timeout(&mut child, timeout) {
            Ok(status) => status,
            Err(error) => {
                let _ = reader.join();
                return Err(error);
            }
        };
        let bytes = reader
            .join()
            .map_err(|_| io::Error::other("Settings CLI reader panicked"))??;
        if !status.success() {
            return Err(io::Error::other("Shared settings unavailable: Host/CLI missing feature, offline or conflicting edit"));
        }
        if bytes.len() as u64 > limit {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Settings response exceeded limit",
            ));
        }
        let response: Value = serde_json::from_slice(&bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        if args.first().and_then(|arg| arg.to_str()) == Some("private-cloud-preferences") {
            let action = args.get(2).and_then(|arg| arg.to_str()).unwrap_or_default();
            validate_private_preference_response(action, &response)?;
        } else {
            validate_desktop_settings_response(
                args.first().and_then(|arg| arg.to_str()),
                &response,
            )?;
        }
        Ok(response)
    }
}
