//! Messages for an ACP Agent that is still working. The protocol has nothing
//! for it, so an Agent takes them only when it says so, each in its own way.
//! A message stays here until the Agent has it: whatever it refuses is sent
//! again as the next turn, and never while it might have been read.
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Steering {
    /// The message waits in the Host until the turn is done.
    #[default]
    Unsupported,
    /// `_session/steering`, an extension that several adapters share.
    Request,
    /// Another `session/prompt` goes into the running turn.
    Prompt,
}

const STEER: &str = "_session/steering";
/// Older ones start a turn of their own when they are idle, and never tell
/// when it ends.
const CODEX_ADAPTER: (&str, [u64; 3]) = ("@agentclientprotocol/codex-acp", [2, 4, 0]);
/// Older ones cancel a question that is still open.
const CLAUDE_ADAPTER: (&str, [u64; 3]) = ("@agentclientprotocol/claude-agent-acp", [0, 90, 0]);
/// Since 1.5.0, but until 1.5.31 a steered turn could hang.
const ANTIGRAVITY: (&str, [u64; 3]) = ("Antigravity ACP Server", [1, 5, 31]);

impl Steering {
    pub(super) fn of(provider: ManagementProvider, initialization: &Value) -> Self {
        let agent = &initialization["agentInfo"];
        let recent = |(name, minimum): (&str, [u64; 3])| {
            agent["name"] != name
                || management_native::parse_version(agent["version"].as_str().unwrap_or_default())
                    .is_some_and(|version| version >= minimum)
        };
        if initialization["_meta"]["steering"]["supported"] == true {
            let usable = recent(CODEX_ADAPTER) && recent(CLAUDE_ADAPTER);
            return if usable {
                Self::Request
            } else {
                Self::Unsupported
            };
        }
        let joins = match provider {
            // Documented, but not announced.
            ManagementProvider::Antigravity => {
                agent["name"] == ANTIGRAVITY.0 && recent(ANTIGRAVITY)
            }
            ManagementProvider::Devin => {
                initialization["agentCapabilities"]["_meta"]["cognition.ai/midTurnPrompts"] == true
            }
            _ => false,
        };
        if joins {
            Self::Prompt
        } else {
            Self::Unsupported
        }
    }

    /// Antigravity refuses a prompt while it waits for an answer.
    pub(crate) fn takes(self, asking: bool) -> bool {
        match self {
            Self::Unsupported => false,
            Self::Request => true,
            Self::Prompt => !asking,
        }
    }
}

/// A message the Agent has, or gets when it can take it.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Steer {
    /// None while the Agent does not have it.
    id: Option<u64>,
    text: String,
    extra: Vec<Value>,
    /// It may have been read before this error, so it is never sent again. The
    /// user is told when its turn comes.
    #[serde(default)]
    failed: Option<i64>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Steers {
    pub(super) way: Steering,
    /// Oldest first, like those of the owner of the conversation.
    waiting: VecDeque<Steer>,
    /// The turn before it ended, and the Agent did not say yet whether it read
    /// this one in there. For the owner its turn has begun.
    unsettled: Option<Steer>,
    /// A prompt that failed while the turn before it still ran.
    refused: Option<(u64, i64)>,
}

impl Steers {
    /// The late answer of such a prompt, now that its turn has begun.
    pub(super) fn overdue(&mut self) -> Option<Incoming> {
        let (id, code) = self.refused.take()?;
        Some(Incoming::Response {
            id: json!(id),
            result: Err(json!({"code":code})),
        })
    }

    pub(super) fn len(&self) -> usize {
        self.waiting.len()
    }

    pub(super) fn begins(&self) -> bool {
        self.unsettled.is_some()
    }
}

impl<R: AsyncRead + Unpin, W: AsyncWrite + Unpin> AcpSession<R, W> {
    pub(crate) fn steering(&self) -> Steering {
        self.steers.way
    }

    pub(super) async fn steer(&mut self, text: &str, extra: Vec<Value>) -> Result<(), AcpError> {
        if self.failed || self.steers.way == Steering::Unsupported {
            return Err(AcpError::InvalidState);
        }
        let mut steer = Steer {
            id: None,
            text: text.to_owned(),
            extra,
            failed: None,
        };
        // The turn ended just before this message could leave.
        if self.prompt_id.is_none() && !self.steers.begins() {
            return self.begin(steer).await;
        }
        let asking = !self.pending_permissions.is_empty();
        if !self.cancelling && self.steers.way.takes(asking) {
            let id = self.request_id()?;
            let session = self.session_id.as_deref().ok_or(AcpError::InvalidState)?;
            let mut request = acp::prompt(id, session, &steer.text, steer.extra.clone())?;
            if self.steers.way == Steering::Request {
                request["method"] = json!(STEER);
                request["params"]["_meta"] = json!({"steering":{"idleBehavior":"promptRequired"}});
            }
            self.failed = true;
            self.wire.send(&request).await?;
            self.failed = false;
            steer.id = Some(id);
        }
        self.steers.waiting.push_back(steer);
        Ok(())
    }

    async fn begin(&mut self, steer: Steer) -> Result<(), AcpError> {
        self.start_prompt_with(&steer.text, steer.extra).await
    }

    /// After a turn ended. The owner goes on with the oldest message.
    pub(super) async fn next_steer(&mut self) -> Result<(), AcpError> {
        let Some(steer) = self.steers.waiting.pop_front() else {
            return Ok(());
        };
        match steer.id {
            None => self.begin(steer).await?,
            Some(_) if self.steers.way == Steering::Request => self.steers.unsettled = Some(steer),
            id => {
                self.steers.refused = id.zip(steer.failed);
                self.prompt_id = id;
            }
        }
        Ok(())
    }

    /// None when the answer belongs to something else.
    pub(super) async fn steer_answered(
        &mut self,
        id: &Value,
        result: &Result<Value, Value>,
    ) -> Result<Option<Option<AcpEvent>>, AcpError> {
        let read = match (self.steers.way, result) {
            (Steering::Prompt, Ok(_)) => true,
            (_, Ok(result)) => {
                matches!(
                    result["outcome"].as_str(),
                    Some("injected" | "startedNewTurn")
                )
            }
            // The Agent says that it did not take it.
            (_, Err(_)) => false,
        };
        let is = |steer: &Steer| steer.id.is_some_and(|known| json!(known) == *id);
        if let Some(at) = self.steers.waiting.iter().position(is) {
            if read {
                self.steers.waiting.remove(at);
                return Ok(Some(Some(AcpEvent::Joined(at))));
            }
            let code = result
                .as_ref()
                .err()
                .and_then(|error| error["code"].as_i64());
            let steer = &mut self.steers.waiting[at];
            // An invalid request was not run. Anything else may have been.
            if self.steers.way == Steering::Request || matches!(code, Some(-32602..=-32600)) {
                steer.id = None;
            } else {
                steer.failed = Some(code.unwrap_or(-32603));
            }
            return Ok(Some(None));
        }
        if self.steers.unsettled.as_ref().is_some_and(is) {
            let Some(steer) = self.steers.unsettled.take() else {
                return Ok(Some(None));
            };
            if !read && !self.cancelling {
                self.begin(steer).await?;
                return Ok(Some(None));
            }
            let stop_reason = if self.cancelling {
                "cancelled"
            } else {
                "end_turn"
            };
            self.cancelling = false;
            self.next_steer().await?;
            return Ok(Some(Some(AcpEvent::PromptFinished {
                stop_reason: stop_reason.to_owned(),
            })));
        }
        // An Agent that takes a second prompt answers the first one early, or
        // all of them at the end. Only the last answer ends the turn.
        let running = self.prompt_id.is_some_and(|running| json!(running) == *id);
        let ended = result
            .as_ref()
            .is_ok_and(|result| result["stopReason"] == "end_turn");
        if running && ended && !self.cancelling && self.steers.way == Steering::Prompt {
            let sent = self
                .steers
                .waiting
                .iter()
                .position(|steer| steer.id.is_some() && steer.failed.is_none());
            if let Some(at) = sent {
                self.prompt_id = self.steers.waiting.remove(at).and_then(|steer| steer.id);
                return Ok(Some(Some(AcpEvent::Joined(at))));
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests;
