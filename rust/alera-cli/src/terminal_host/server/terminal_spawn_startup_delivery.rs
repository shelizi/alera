use crate::terminal_host::host_error::HostResult;
use crate::terminal_host::session::PtyWriteCompletion;

use super::deferred_admission::DeferredRequestClass;
use super::{ServerActor, ServerCommand};

const STARTUP_INPUT_DELAY_MS: u64 = 120;
const STARTUP_SUBMIT_DELAY_MS: u64 = 500;

impl ServerActor {
    pub(super) fn schedule_terminal_startup_input(
        &self,
        session_id: String,
        session_instance_id: u64,
        interactive_shell: String,
        command: String,
        peer_prompt: Option<String>,
    ) -> HostResult<()> {
        let inbox = self.inbox.clone();
        self.deferred_admission.schedule_delayed(
            std::time::Duration::from_millis(STARTUP_INPUT_DELAY_MS),
            DeferredRequestClass::Maintenance,
            "terminal.startup.input",
            None,
            async move {
                let _ = inbox.send(ServerCommand::TerminalStartupInput {
                    session_id,
                    session_instance_id,
                    interactive_shell,
                    command,
                    peer_prompt,
                });
            },
        )
    }

    pub(super) fn handle_terminal_startup_input(
        &mut self,
        session_id: String,
        session_instance_id: u64,
        interactive_shell: String,
        command: String,
        peer_prompt: Option<String>,
    ) {
        if peer_prompt.is_some() {
            // The fixed command goes out first, with its own Enter. The task
            // follows through the same paste a message uses, after the shell
            // has consumed that command. A `.cmd` shim otherwise reparses it.
            let message = {
                let Some(session) = self.sessions.get_mut(&session_id) else {
                    return;
                };
                if session.instance_id() != session_instance_id || !session.running() {
                    return;
                }
                if session.initial_agent_prompt_delivered {
                    return;
                }
                let prompt = peer_prompt.as_deref().unwrap_or_default();
                let command_bytes = crate::terminal_host::orchestration::agent_prompt_injection::build_plain_startup_command_bytes(&command);
                let paste_bytes = crate::terminal_host::orchestration::agent_prompt_injection::build_agent_prompt_paste_bytes(prompt);
                match session.queue_write_deferred(
                    PtyWriteCompletion::StartupPaste {
                        session_instance_id,
                    },
                    &command_bytes,
                    std::time::Duration::from_millis(STARTUP_SUBMIT_DELAY_MS),
                    &paste_bytes,
                ) {
                    Ok(()) => {
                        session.initial_agent_prompt_delivered = true;
                        None
                    }
                    Err(error) => Some(error.wire_message()),
                }
            };
            if let Some(message) = message {
                self.broadcast_terminal_error(&session_id, message);
            }
            return;
        }
        let Some(session) = self.sessions.get_mut(&session_id) else {
            return;
        };
        if session.instance_id() != session_instance_id || !session.running() {
            return;
        }
        let uses_paste = crate::terminal_host::orchestration::agent_prompt_injection::should_use_bracketed_paste_for_startup(&command)
            && crate::terminal_host::orchestration::agent_prompt_injection::shell_supports_bracketed_paste(&interactive_shell);
        let bytes = if uses_paste {
            crate::terminal_host::orchestration::agent_prompt_injection::build_agent_prompt_paste_bytes(&command)
        } else {
            crate::terminal_host::orchestration::agent_prompt_injection::build_plain_startup_command_bytes(&command)
        };
        let completion = if uses_paste {
            PtyWriteCompletion::StartupPaste {
                session_instance_id,
            }
        } else {
            PtyWriteCompletion::StartupPlain {
                session_instance_id,
            }
        };
        if let Err(error) = session.queue_write(completion, &bytes) {
            self.broadcast_terminal_error(&session_id, error.wire_message());
        }
    }

    pub(super) fn schedule_terminal_startup_submit(
        &self,
        session_id: String,
        session_instance_id: u64,
    ) -> HostResult<()> {
        let inbox = self.inbox.clone();
        self.deferred_admission.schedule_delayed(
            std::time::Duration::from_millis(STARTUP_SUBMIT_DELAY_MS),
            DeferredRequestClass::Maintenance,
            "terminal.startup.submit",
            None,
            async move {
                let _ = inbox.send(ServerCommand::TerminalStartupSubmit {
                    session_id,
                    session_instance_id,
                });
            },
        )
    }

    pub(super) fn handle_terminal_startup_submit(
        &mut self,
        session_id: String,
        session_instance_id: u64,
    ) {
        let Some(session) = self.sessions.get_mut(&session_id) else {
            return;
        };
        if session.instance_id() != session_instance_id || !session.running() {
            return;
        }
        if let Err(error) = session.queue_write(
            PtyWriteCompletion::StartupSubmit {
                session_instance_id,
            },
            crate::terminal_host::orchestration::agent_prompt_injection::AGENT_PROMPT_SUBMIT,
        ) {
            self.broadcast_terminal_error(&session_id, error.wire_message());
        }
    }
}
