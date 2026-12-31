//! The bounded, no-start CLI verbs for terminals and Agent history.
use super::*;

impl RuntimeCliBridge {
    /// Internal subprocess parameters; the Agent adapter still checks for an
    /// existing Host and can invoke only strict no-start CLI verbs.
    pub fn open_external_terminal(
        &self,
        handle: &str,
        workspace: &str,
        tab: &str,
        title: &str,
        git_bash: Option<&Path>,
    ) -> io::Result<&'static str> {
        use crate::external_terminal::{open_verified_terminal, valid_id, ExternalAttachTarget};
        if ![handle, workspace, tab].iter().all(|id| valid_id(id)) {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Invalid external terminal identity",
            ));
        }
        let response = self.terminal_json(&[
            OsString::from("external-attach-target"),
            OsString::from(format!("--handle={handle}")),
            OsString::from(format!("--expected-workspace-id={workspace}")),
            OsString::from(format!("--expected-tab-id={tab}")),
        ])?;
        let target = ExternalAttachTarget::parse(response, handle, workspace, tab)?;
        open_verified_terminal(
            &self.executable,
            &self.runtime_dir,
            &target,
            title,
            git_bash,
        )
    }

    /// Only allow listing, reading, workspace listing, explicit creation and
    /// input to an existing Host. --no-start is mandatory; older CLI builds
    /// fail closed, rather than silently starting a new runtime host or
    /// owning a PTY.
    pub(crate) fn terminal_json(&self, args: &[OsString]) -> io::Result<Value> {
        self.terminal_json_io(args, None)
    }

    /// Explicit user input takes the child process's stdin pipe so command
    /// text cannot leak through the operating system process argument list.
    pub(crate) fn terminal_json_with_input(
        &self,
        args: &[OsString],
        input: &[u8],
    ) -> io::Result<Value> {
        self.terminal_json_io(args, Some(input))
    }

    /// User-initiated Agent Terminal model menu RPCs (`terminalModel.{get,switch,cancel}`).
    pub fn terminal_model_request(&self, method: &str, payload: Value) -> io::Result<Value> {
        if !matches!(
            method,
            "terminalModel.get" | "terminalModel.switch" | "terminalModel.cancel"
        ) {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Unsupported terminal model menu request.",
            ));
        }
        self.rpc_json_with_fallback(method, payload, || {
            Err(io::Error::new(
                ErrorKind::Unsupported,
                "Update the Host to use the Agent Terminal model menu.",
            ))
        })
    }

    /// Explicit, bounded summary action on the selected registered conversation.
    pub fn summarize_agent_context(
        &self,
        workspace: &str,
        tab: &str,
        session: &str,
        conversation: &str,
        report_at: Option<&str>,
    ) -> io::Result<()> {
        let mut args: Vec<OsString> = [
            "context-summarize",
            "--workspace-id",
            workspace,
            "--tab-id",
            tab,
            "--session-id",
            session,
            "--conversation-id",
            conversation,
            "--confirm-summary",
        ]
        .into_iter()
        .map(OsString::from)
        .collect();
        if let Some(at) = report_at {
            args.extend([OsString::from("--report-at"), OsString::from(at)]);
        } else {
            args.push(OsString::from("--overall"));
        }
        let response = self.terminal_json(&args)?;
        if response.get("queued").and_then(Value::as_bool) == Some(true) {
            Ok(())
        } else {
            Err(io::Error::other("Host did not accept the summary request"))
        }
    }

    fn terminal_json_io(&self, args: &[OsString], input: Option<&[u8]>) -> io::Result<Value> {
        let verb = args.first().and_then(|arg| arg.to_str());
        let allowed = match (verb, input.is_some()) {
            (Some("list" | "read"), false) | (Some("write"), true) => true,
            (Some("history-search"), true) => {
                args.len() >= 3
                    && args[1] == OsString::from("--stdin")
                    && args[2] == OsString::from("--consent-index-user-text")
                    && (args.len() - 3) % 2 == 0
                    && args[3..].chunks_exact(2).all(|pair| {
                        matches!(
                            pair[0].to_str(),
                            Some("--provider" | "--account-id" | "--project-id" | "--workspace-id")
                        ) && pair[1].to_str().is_some_and(|value| {
                            !value.is_empty()
                                && value.len() <= 256
                                && !value.chars().any(char::is_control)
                        })
                    })
                    && input.is_some_and(|bytes| !bytes.is_empty() && bytes.len() <= 1024)
            }
            (Some("history-resume"), false) => {
                args.len() == 17
                    && [
                        (1, "--provider"),
                        (3, "--account-id"),
                        (5, "--project-id"),
                        (7, "--workspace-id"),
                        (9, "--session-id"),
                        (11, "--profile-id"),
                        (13, "--client-mutation-id"),
                        (15, "--confirm-account"),
                        (16, "--confirm-resume"),
                    ]
                    .iter()
                    .all(|(index, name)| args[*index] == OsString::from(name))
                    && args[2]
                        .to_str()
                        .is_some_and(|p| matches!(p, "claude" | "codex"))
                    && args[4].to_str().is_some_and(|account| {
                        !account.is_empty()
                            && account.len() <= 256
                            && !account.chars().any(char::is_control)
                    })
                    && [6, 8, 12].iter().all(|index| {
                        args[*index].to_str().is_some_and(|v| {
                            !v.is_empty() && v.len() <= 256 && !v.chars().any(char::is_control)
                        })
                    })
                    && [10, 14].iter().all(|index| {
                        args[*index]
                            .to_str()
                            .is_some_and(|v| uuid::Uuid::parse_str(v).is_ok())
                    })
            }
            (Some("history-locate"), false) => {
                args.len() == 11
                    && [
                        (1, "--provider"),
                        (3, "--account-id"),
                        (5, "--project-id"),
                        (7, "--workspace-id"),
                        (9, "--session-id"),
                    ]
                    .iter()
                    .all(|(index, flag)| args[*index] == OsString::from(flag))
                    && args[2]
                        .to_str()
                        .is_some_and(|value| matches!(value, "codex" | "claude"))
                    && [4, 6, 8].iter().all(|index| {
                        args[*index].to_str().is_some_and(|value| {
                            !value.is_empty()
                                && value.len() <= 256
                                && !value.chars().any(char::is_control)
                        })
                    })
                    && args[10].to_str().is_some_and(|value| {
                        uuid::Uuid::parse_str(value).is_ok_and(|parsed| parsed.to_string() == value)
                    })
            }
            (Some("history-messages"), false) => {
                // Only the exact consented, read-only original-history request.
                matches!(args.len(), 8 | 10)
                    && [
                        (1, "--workspace-id"),
                        (3, "--tab-id"),
                        (5, "--max-messages"),
                        (7, "--confirm-read"),
                    ]
                    .iter()
                    .all(|(index, flag)| args[*index] == OsString::from(flag))
                    && [2, 4].iter().all(|index| {
                        args[*index].to_str().is_some_and(|id| {
                            !id.is_empty()
                                && id.len() <= 256
                                && !id.starts_with('-')
                                && !id.chars().any(char::is_control)
                        })
                    })
                    && args[6] == OsString::from("30")
                    && (args.len() == 8
                        || (args[8] == OsString::from("--before")
                            && args[9]
                                .to_str()
                                .and_then(|value| value.parse::<u64>().ok())
                                .is_some_and(|cursor| cursor > 0)))
            }
            (Some("context-summarize"), false) => {
                matches!(args.len(), 11 | 12)
                    && [
                        "--workspace-id",
                        "--tab-id",
                        "--session-id",
                        "--conversation-id",
                    ]
                    .iter()
                    .enumerate()
                    .all(|(index, flag)| {
                        args[1 + index * 2] == OsString::from(flag)
                            && args[2 + index * 2].to_str().is_some_and(|id| {
                                !id.is_empty()
                                    && id.len() <= 256
                                    && !id.chars().any(char::is_control)
                            })
                    })
                    && args[9] == OsString::from("--confirm-summary")
                    && ((args.len() == 11 && args[10] == OsString::from("--overall"))
                        || (args.len() == 12
                            && args[10] == OsString::from("--report-at")
                            && args[11].to_str().is_some_and(|at| {
                                !at.is_empty()
                                    && at.len() <= 64
                                    && !at.chars().any(char::is_control)
                            })))
            }
            (Some("history-clear"), false) => args.len() == 1,
            // Workspace listing and terminal creation are Host requests with
            // no stdin payload; both still require --no-start below.
            (Some("workspaces"), false) => args.len() == 1,
            (Some("external-attach-target"), false) => {
                args.len() == 4
                    && [
                        "--handle=",
                        "--expected-workspace-id=",
                        "--expected-tab-id=",
                    ]
                    .iter()
                    .enumerate()
                    .all(|(index, prefix)| {
                        args[index + 1]
                            .to_str()
                            .and_then(|value| value.strip_prefix(prefix))
                            .is_some_and(crate::external_terminal::valid_id)
                    })
            }
            (Some("create"), false) => is_create_terminal_args(args),
            (Some("create-agent"), false) => is_create_agent_terminal_args(args),
            (Some("resize"), false) => is_resize_terminal_args(args),
            (Some("close-verified"), false) => {
                args.len() == 5
                    && [
                        "--handle=",
                        "--expected-workspace-id=",
                        "--expected-tab-id=",
                    ]
                    .iter()
                    .enumerate()
                    .all(|(i, prefix)| {
                        args[i + 1]
                            .to_str()
                            .and_then(|s| s.strip_prefix(prefix))
                            .is_some_and(|s| {
                                !s.is_empty()
                                    && s.len() <= 128
                                    && s.bytes().all(|b| {
                                        b.is_ascii_alphanumeric()
                                            || matches!(b, b'-' | b'_' | b'.' | b':')
                                    })
                            })
                    })
                    && matches!(args[4].to_str(), Some("--confirm-close" | "--inspect-only"))
            }
            _ => false,
        };
        if !allowed {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "GPUI permits only bounded allowlisted no-start terminal and history verbs",
            ));
        }
        if !self.runtime_dir.join("host.json").is_file()
            && !self.runtime_dir.join("runtime-host.json").is_file()
        {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "No existing runtime host control file",
            ));
        }
        let mut command = windowless_command(&self.executable);
        command
            .args(terminal_cli_arguments(&self.runtime_dir, args))
            .env_remove("ALERA_WORKSPACE_ID")
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = command.spawn()?;
        if let Some(bytes) = input {
            let result = child
                .stdin
                .take()
                .ok_or_else(|| io::Error::other("CLI stdin pipe unavailable"))
                .and_then(|mut stdin| stdin.write_all(bytes));
            if let Err(error) = result {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        }
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("CLI stdout pipe unavailable"))?;
        // A page may contain 30 x 8,000 chars, escaped into JSON.
        // Keep the original 512 KiB limit on all other terminal verbs.
        let output_limit = if verb == Some("history-messages") {
            2 * 1024 * 1024
        } else {
            512 * 1024
        };
        let reader = thread::spawn(move || -> io::Result<Vec<u8>> {
            let mut bytes = Vec::new();
            stdout.take(output_limit + 1).read_to_end(&mut bytes)?;
            Ok(bytes)
        });
        let deadline = if matches!(
            verb,
            Some("history-search" | "history-resume" | "history-locate" | "history-messages")
        ) {
            Duration::from_secs(45)
        } else {
            PROBE_TIMEOUT
        };
        let status = match wait_with_timeout(&mut child, deadline) {
            Ok(status) => status,
            Err(error) => {
                let _ = reader.join();
                return Err(error);
            }
        };
        let bytes = reader
            .join()
            .map_err(|_| io::Error::other("CLI response reader panicked"))??;
        if !status.success() {
            return Err(io::Error::other(format!(
                "Alera CLI failed ({status}): Host may be offline, incompatible, or CLI lacks --no-start"
            )));
        }
        if bytes.len() as u64 > output_limit {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Terminal CLI output exceeded {} KiB", output_limit / 1024),
            ));
        }
        serde_json::from_slice(&bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    }
}

#[cfg(test)]
#[path = "runtime_bridge_terminal_verbs_tests.rs"]
mod tests;
