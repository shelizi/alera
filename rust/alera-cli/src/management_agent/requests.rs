//! What the apps, the group chat and the tools of an Agent ask of a conversation.
use super::*;

/// A deferred search is bound to the exact live turn that requested it.
/// Holding this lease never keeps a stopped ACP process or its token alive.
#[derive(Clone)]
pub(crate) struct ManagementSearchLease {
    shared: std::sync::Weak<Mutex<State>>,
    generation: String,
    turn: String,
}

impl ManagementSearchLease {
    pub(crate) fn is_current(&self) -> bool {
        self.shared.upgrade().is_some_and(|shared| {
            let s = state(&shared);
            s.generation == self.generation
                && s.turn.as_deref() == Some(self.turn.as_str())
                && matches!(s.phase, Phase::Running | Phase::Queued)
                && s.mcp_token.is_some()
        })
    }
}

impl ManagementAgent {
    pub(crate) fn mcp_session_owner(
        &self,
        generation: &str,
    ) -> Result<Option<String>, ManagerError> {
        let run = self.exact(generation)?;
        let s = state(&run.shared);
        if !matches!(s.phase, Phase::Running | Phase::Queued) || s.mcp_token.is_none() {
            return Err(ManagerError::State);
        }
        Ok(s.management_session_id.clone())
    }

    /// The saved chat of a program, in whatever phase it is.
    pub(crate) fn chat_of_program(&self, generation: &str) -> Result<Option<String>, ManagerError> {
        let run = self.exact(generation)?;
        let chat = state(&run.shared).management_session_id.clone();
        Ok(chat)
    }

    /// Host-minted capability is independent of every PTY and revoked on stop.
    pub fn authorize_mcp(&self, generation: &str, token: &str, mark_discovered: bool) -> bool {
        let Ok(run) = self.exact(generation) else {
            return false;
        };
        let mut s = state(&run.shared);
        if !s.phase.active() || s.phase == Phase::Stopping {
            return false;
        }
        let Some(expected) = s.mcp_token.as_ref() else {
            return false;
        };
        let actual = token.as_bytes();
        let expected = expected.as_bytes();
        if actual.len() != 64 || expected.len() != 64 {
            return false;
        }
        let mut difference = 0u8;
        for (a, b) in actual.iter().zip(expected) {
            difference |= a ^ b;
        }
        if difference != 0 {
            return false;
        }
        if mark_discovered && !s.mcp_discovered {
            s.mcp_discovered = true;
            s.notify_changed();
        }
        true
    }

    pub(crate) fn search_lease(
        &self,
        generation: &str,
        token: &str,
    ) -> Option<ManagementSearchLease> {
        if !self.authorize_mcp(generation, token, true) {
            return None;
        }
        let run = self.exact(generation).ok()?;
        let s = state(&run.shared);
        if !matches!(s.phase, Phase::Running | Phase::Queued) || s.mcp_token.is_none() {
            return None;
        }
        Some(ManagementSearchLease {
            shared: Arc::downgrade(&run.shared),
            generation: generation.to_owned(),
            turn: s.turn.clone()?,
        })
    }

    pub fn events(
        &self,
        generation: &str,
        after: u64,
        limit: usize,
    ) -> Result<Value, ManagerError> {
        state(&self.exact(generation)?.shared).page(after, limit)
    }

    pub fn set_config_option(
        &self,
        generation: &str,
        config_id: &str,
        value: &str,
    ) -> Result<Value, ManagerError> {
        let run = self.exact(generation)?;
        let mut s = state(&run.shared);
        if s.phase != Phase::Ready || s.config_change_pending || !s.pending.is_empty() {
            return Err(ManagerError::State);
        }
        if !acp::management_config_allows(&s.config_options, config_id, value) {
            return Err(ManagerError::Input);
        }
        run.commands
            .try_send(Command::SetConfigOption {
                config_id: config_id.to_owned(),
                value: value.to_owned(),
            })
            .map_err(|_| ManagerError::Queue)?;
        s.config_change_pending = true;
        s.config_change_error = None;
        Ok(json!({"accepted":true}))
    }

    pub fn prompt(&self, generation: &str, text: String) -> Result<Value, ManagerError> {
        self.prompt_with(generation, text, Vec::new(), None)
    }

    /// A message of Alera itself. `about` says in fields what it is, for the
    /// chats that show it.
    pub(crate) fn prompt_wake(
        &self,
        generation: &str,
        text: String,
        about: Value,
    ) -> Result<Value, ManagerError> {
        self.prompt_from(
            generation,
            text,
            Vec::new(),
            Some("wake"),
            None,
            None,
            about,
            "",
        )
    }

    pub(crate) fn prompt_with(
        &self,
        generation: &str,
        text: String,
        attached: Vec<attachments::Attachment>,
        origin: Option<&'static str>,
    ) -> Result<Value, ManagerError> {
        self.prompt_from(
            generation,
            text,
            attached,
            origin,
            None,
            None,
            Value::Null,
            "",
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn prompt_from(
        &self,
        generation: &str,
        text: String,
        attached: Vec<attachments::Attachment>,
        origin: Option<&'static str>,
        room_message: Option<&str>,
        project: Option<AboutProject>,
        wake: Value,
        wire_appendix: &str,
    ) -> Result<Value, ManagerError> {
        if text.trim().is_empty() && attached.is_empty() || text.len() > acp::MAX_PROMPT_BYTES {
            return Err(ManagerError::Input);
        }
        let run = self.exact(generation)?;
        let mut s = state(&run.shared);
        let mut wire_text = about_project::words(&text, project.as_ref());
        wire_text.push_str(wire_appendix);
        let busy = matches!(s.phase, Phase::Queued | Phase::Running | Phase::Cancelling)
            || (s.phase == Phase::Ready && (s.config_change_pending || !s.held.is_empty()));
        if busy {
            if s.held.len() >= joining::MAX_HELD {
                return Err(ManagerError::Queue);
            }
            let turn = uuid::Uuid::new_v4().to_string();
            let reason = s
                .takes_none()
                .unwrap_or("Waits until the current turn finishes.");
            s.held.push_back(joining::HeldPrompt::new(
                turn.clone(),
                text,
                wire_text,
                origin,
                room_message,
                attached,
                project.as_ref(),
                wake,
            ));
            return Ok(json!({
                "accepted": true,
                "queued": true,
                "turnId": turn,
                "waitingId": turn,
                "reason": reason,
            }));
        }
        if s.phase != Phase::Ready || s.config_change_pending {
            return Err(ManagerError::State);
        }
        let turn = uuid::Uuid::new_v4().to_string();
        run.commands
            .try_send(Command::Prompt {
                turn: turn.clone(),
                text: wire_text,
                attached: attached.clone(),
            })
            .map_err(|_| ManagerError::Queue)?;
        s.turn = Some(turn.clone());
        s.turn_started = Some(tokio::time::Instant::now());
        s.tool_reviews.clear();
        s.end_reply(false, false);
        s.prompted();
        s.phase = Phase::Queued;
        s.actions.invalidate_pending();
        let mut message = json!({"kind":"userPrompt","turnId":turn,"text":text});
        if !attached.is_empty() {
            message["attachments"] = attachments::listed(&attached);
        }
        if let Some(project) = &project {
            message["project"] = project.event();
        }
        // Older apps show the text and ignore who sent it.
        if let Some(origin) = origin {
            message["origin"] = json!(origin);
        }
        if !wake.is_null() {
            message["wake"] = wake;
        }
        s.answers = room_message.map(str::to_owned);
        s.alone = false;
        if let Some(id) = room_message {
            message["message"] = json!(id);
        }
        s.push(message);
        Ok(json!({"accepted":true,"turnId":turn}))
    }

    pub fn cancel(&self, generation: &str, turn: &str) -> Result<Value, ManagerError> {
        let run = self.exact(generation)?;
        let mut s = state(&run.shared);
        if s.turn.as_deref() != Some(turn) {
            let Some(at) = s.waiting.iter().position(|waiting| waiting.turn == turn) else {
                return Err(ManagerError::Stale);
            };
            if !s.waiting[at].cancelled {
                run.commands
                    .try_send(Command::Cancel {
                        turn: turn.to_owned(),
                    })
                    .map_err(|_| ManagerError::Queue)?;
                s.waiting[at].cancelled = true;
            }
            return Ok(json!({"accepted":true}));
        }
        if s.phase == Phase::Cancelling {
            return Ok(json!({"accepted":true}));
        }
        if !matches!(s.phase, Phase::Queued | Phase::Running) {
            return Err(ManagerError::State);
        }
        run.commands
            .try_send(Command::Cancel {
                turn: turn.to_owned(),
            })
            .map_err(|_| ManagerError::Queue)?;
        s.phase = Phase::Cancelling;
        s.actions.invalidate_pending();
        Ok(json!({"accepted":true}))
    }

    pub fn permission(
        &self,
        generation: &str,
        turn: &str,
        key: &str,
        option: Option<String>,
    ) -> Result<Value, ManagerError> {
        let run = self.exact(generation)?;
        let mut s = state(&run.shared);
        if s.turn.as_deref() != Some(turn) {
            return Err(ManagerError::Stale);
        }
        if s.phase != Phase::Running {
            return Err(ManagerError::State);
        }
        let pending = s
            .pending
            .iter_mut()
            .find(|p| p.key == key)
            .ok_or(ManagerError::Stale)?;
        if pending.claimed {
            return Err(ManagerError::State);
        }
        if option
            .as_deref()
            .is_some_and(|id| !management_permission_review::permits(&pending.review, id))
        {
            return Err(ManagerError::Input);
        }
        acp::permission_response(&pending.id, &pending.params, option.as_deref())
            .map_err(|_| ManagerError::Input)?;
        run.commands
            .try_send(Command::Permission {
                turn: turn.to_owned(),
                key: key.to_owned(),
                id: pending.id.clone(),
                option,
            })
            .map_err(|_| ManagerError::Queue)?;
        pending.claimed = true;
        Ok(json!({"accepted":true}))
    }

    pub fn stop(&mut self, generation: &str) -> Result<Value, ManagerError> {
        let run = self.exact(generation)?;
        run.request_stop();
        Ok(state(&run.shared).status())
    }
}

#[cfg(test)]
#[path = "requests_tests.rs"]
mod tests;
