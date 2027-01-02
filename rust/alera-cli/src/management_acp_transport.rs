//! Local ACP stdio connection. Deliberately independent of PTY and UI lifecycle.
use crate::bot_worker::{Attached, WorkerLink};
use crate::management_native::NativeProblem;
use crate::management_native::{
    self, Bridge, Connect, Kept, Launch, Ledger, Progress, SIGN_IN, STRAY_REQUESTS,
};
use alera_core::management_acp::{
    self as acp, Incoming, ManagementConfigOption, ManagementConnection, ManagementProvider,
    NegotiatedCapabilities, StdioMcpServer,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, VecDeque},
    io,
    path::Path,
    process::Stdio,
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader},
    process::{Child, Command},
    time::timeout,
};

mod own_turns;
mod steering;
pub(crate) use steering::Steering;
use steering::Steers;

const SETUP_TIMEOUT: Duration = Duration::from_secs(45);
const MAX_PENDING_PERMISSIONS: usize = 16;
const MAX_SETUP_UPDATES: usize = 512;
const MAX_SETUP_UPDATE_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum AcpError {
    #[error("ACP I/O failed: {0}")]
    Io(#[from] io::Error),
    #[error("ACP protocol error: {0}")]
    Protocol(#[from] acp::ProtocolError),
    #[error("ACP adapter closed the stream")]
    Closed,
    #[error("ACP adapter returned an invalid or unexpected response")]
    UnexpectedResponse,
    #[error("ACP adapter rejected a request (code {0})")]
    Remote(i64),
    #[error("ACP setup timed out")]
    Timeout,
    #[error("ACP connection is no longer usable")]
    Failed,
    #[error("No active ACP session or a prompt is already running")]
    InvalidState,
    #[error("ACP setup replay exceeded the bounded buffer")]
    ReplayLimit,
    #[error("ACP executable and working directory must be explicit absolute local paths")]
    InvalidLaunch,
    #[error("{0}")]
    NoProgram(NativeProblem),
    #[error("Management session storage could not confirm the native conversation or history")]
    Storage,
    #[error("The editor assistant works with Claude Code itself, with Alera's tools on, or with Devin. Update Claude Code, choose Devin, or continue in chat.")]
    Unlimited,
    #[error("Devin could not be held in Ask mode without tools, so the editor assistant stopped. Nothing was written. Try again, or continue in chat.")]
    EditorNotHeld,
}

/// A single reader owns the partial frame buffer. Dropping a pending receive
/// (e.g. to accept a UI cancel) retains all bytes already consumed.
pub struct AcpWire<R, W> {
    reader: BufReader<R>,
    writer: W,
    partial: Vec<u8>,
    failed: bool,
    /// Whole messages of each side, to tell a kept conversation how far it is.
    progress: Progress,
}

impl<R: AsyncRead + Unpin, W: AsyncWrite + Unpin> AcpWire<R, W> {
    pub fn new(reader: R, writer: W) -> Self {
        Self {
            reader: BufReader::new(reader),
            writer,
            partial: Vec::new(),
            failed: false,
            progress: Progress::default(),
        }
    }

    /// The owner must finish each write before starting another operation.
    pub async fn send(&mut self, value: &Value) -> Result<(), AcpError> {
        if self.failed {
            return Err(AcpError::Failed);
        }
        let mut bytes = serde_json::to_vec(value).map_err(|_| acp::ProtocolError::InvalidJson)?;
        if bytes.len() > acp::MAX_SENT_FRAME_BYTES {
            return Err(acp::ProtocolError::FrameTooLarge.into());
        }
        bytes.push(b'\n');
        // Fail closed if an in-flight write is cancelled or only partly sent.
        self.failed = true;
        self.writer.write_all(&bytes).await?;
        self.writer.flush().await?;
        self.progress.sent += 1;
        self.failed = false;
        Ok(())
    }

    pub async fn receive(&mut self) -> Result<Incoming, AcpError> {
        if self.failed {
            return Err(AcpError::Failed);
        }
        loop {
            let buf = match self.reader.fill_buf().await {
                Ok(buf) => buf,
                Err(e) => {
                    self.failed = true;
                    return Err(e.into());
                }
            };
            if buf.is_empty() {
                self.failed = true;
                return if self.partial.is_empty() {
                    Err(AcpError::Closed)
                } else {
                    Err(acp::ProtocolError::InvalidEnvelope.into())
                };
            }
            let newline = buf.iter().position(|b| *b == b'\n');
            let len = newline.unwrap_or(buf.len());
            if self.partial.len() + len > acp::MAX_FRAME_BYTES {
                self.failed = true;
                return Err(acp::ProtocolError::FrameTooLarge.into());
            }
            self.partial.extend_from_slice(&buf[..len]);
            self.reader.consume(len + usize::from(newline.is_some()));
            if newline.is_some() {
                let decoded = acp::decode(&self.partial);
                self.partial.clear();
                self.progress.received += 1;
                if decoded.is_err() {
                    self.failed = true;
                }
                return decoded.map_err(Into::into);
            }
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum AcpEvent {
    Update(Value),
    Permission {
        id: Value,
        params: Value,
    },
    /// The Agent read this one of the waiting messages in its running turn.
    Joined(usize),
    /// The program works although nobody asked it to. A message it did not
    /// read yet waits. The end comes like that of any other turn.
    OwnTurn,
    /// It said so only at the end, and what it said since the last message
    /// does not answer that one, which it reads now.
    WasOwnTurn,
    /// What the program says about such turns meanwhile (`own_turns`).
    AboutOwnTurns(Value),
    PromptFinished {
        stop_reason: String,
    },
    PromptRejected {
        code: i64,
        quota_exhausted: bool,
    },
    ToolsRenewed(ToolsNow),
}

/// The tools of Alera an Agent has after it was offered newer ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolsNow {
    New,
    Former,
    Missing,
}

/// One ACP process owns one management conversation; a future Host actor
/// serializes commands and select!s between receive() and local UI requests.
/// No project terminal handle or raw shell input is accepted.
pub struct AcpSession<R, W> {
    wire: AcpWire<R, W>,
    next_id: u64,
    pub capabilities: NegotiatedCapabilities,
    pub initialization: Value,
    session_id: Option<String>,
    provider: Option<ManagementProvider>,
    config_options: Vec<ManagementConfigOption>,
    signed_out: bool,
    legacy_model: Option<ManagementConfigOption>,
    prompt_id: Option<u64>,
    /// It works on a turn that nobody asked for (`own_turns`).
    own: bool,
    /// Came while an option was set. Received, but not handled yet.
    missed: VecDeque<Incoming>,
    /// Prompts sent while another one ran, oldest first. Only of a native
    /// program; those for an adapter are in `steers`.
    waiting: VecDeque<u64>,
    steers: Steers,
    cancelling: bool,
    pending_permissions: Vec<(Value, Value)>,
    native: bool,
    failed: bool,
    /// Whether this Agent is asked what the user may write next.
    suggests: bool,
    suggestion: u64,
    /// The request for newer tools that was not answered yet.
    renewal: Option<String>,
    ledger: Option<Arc<Ledger>>,
    /// Requests of the Host before this one, whose answers mean nothing now.
    strays: std::ops::Range<u64>,
}

/// A conversation as the next Host needs it.
#[derive(Serialize, Deserialize)]
struct SavedSession {
    next_id: u64,
    capabilities: NegotiatedCapabilities,
    session_id: Option<String>,
    config_options: Vec<ManagementConfigOption>,
    #[serde(default)]
    signed_out: bool,
    legacy_model: Option<ManagementConfigOption>,
    prompt_id: Option<u64>,
    #[serde(default)]
    own: bool,
    waiting: VecDeque<u64>,
    cancelling: bool,
    pending_permissions: Vec<(Value, Value)>,
    suggests: bool,
    suggestion: u64,
    #[serde(default)]
    steers: Steers,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    session: SavedSession,
    /// Of the owner of the conversation.
    owner: Value,
}

/// Its answer is optional, so it must not be mistaken for that of a request.
const SUGGESTION_ID: &str = "alera-suggestion-";
/// Neither must one that an earlier Host asked for.
const RENEWAL_ID: &str = "alera-tools-";

fn answers_suggestion(id: &Value) -> bool {
    id.as_str().is_some_and(|id| id.starts_with(SUGGESTION_ID))
}

impl<R: AsyncRead + Unpin, W: AsyncWrite + Unpin> AcpSession<R, W> {
    pub async fn initialize(mut wire: AcpWire<R, W>, version: &str) -> Result<Self, AcpError> {
        let (initialization, _) = timeout(SETUP_TIMEOUT, async {
            wire.send(&acp::initialize(1, version)).await?;
            await_setup_response(&mut wire, 1, false).await
        })
        .await
        .map_err(|_| AcpError::Timeout)??;
        let capabilities = NegotiatedCapabilities::from_initialize(&initialization)?;
        Ok(Self {
            wire,
            next_id: 2,
            capabilities,
            initialization,
            session_id: None,
            provider: None,
            config_options: Vec::new(),
            signed_out: false,
            legacy_model: None,
            prompt_id: None,
            own: false,
            missed: VecDeque::new(),
            waiting: VecDeque::new(),
            steers: Steers::default(),
            cancelling: false,
            pending_permissions: Vec::new(),
            native: false,
            failed: false,
            suggests: false,
            suggestion: 0,
            renewal: None,
            ledger: None,
            strays: 0..0,
        })
    }

    pub(crate) fn ledger(&self) -> Option<Arc<Ledger>> {
        self.ledger.clone()
    }

    pub(crate) fn progress(&self) -> Progress {
        self.wire.progress
    }

    pub(crate) fn pending_permission_ids(&self) -> Vec<Value> {
        let pending = self.pending_permissions.iter();
        pending.map(|(id, _)| id.clone()).collect()
    }

    /// How many messages the Agent has: the one it works on and those waiting.
    pub(crate) fn open_prompts(&self) -> (bool, usize) {
        (
            self.works() || self.steers.begins(),
            self.waiting.len() + self.steers.len(),
        )
    }

    /// Everything up to here, with the state of the owner, survives the Host.
    /// Call it only after every received message was handled.
    pub(crate) async fn keep(&self, busy: bool, owner: Value) {
        let Some(ledger) = self
            .ledger
            .as_ref()
            .filter(|_| !self.failed && self.missed.is_empty())
        else {
            return;
        };
        let saved = Saved {
            session: SavedSession {
                next_id: self.next_id,
                capabilities: self.capabilities.clone(),
                session_id: self.session_id.clone(),
                config_options: self.config_options.clone(),
                signed_out: self.signed_out,
                legacy_model: self.legacy_model.clone(),
                prompt_id: self.prompt_id,
                own: self.own,
                waiting: self.waiting.clone(),
                cancelling: self.cancelling,
                pending_permissions: self.pending_permissions.clone(),
                suggests: self.suggests,
                suggestion: self.suggestion,
                steers: self.steers.clone(),
            },
            owner,
        };
        ledger.keep(self.wire.progress, busy, json!(saved)).await;
    }

    fn request_id(&mut self) -> Result<u64, AcpError> {
        if self.failed {
            return Err(AcpError::Failed);
        }
        let id = self.next_id;
        self.next_id = id.checked_add(1).ok_or(AcpError::Failed)?;
        Ok(id)
    }

    pub fn session_id(&self) -> Option<&str> {
        self.session_id.as_deref()
    }

    #[cfg(test)]
    pub(crate) fn set_provider(&mut self, provider: ManagementProvider) {
        self.provider = Some(provider);
    }

    pub fn config_options(&self) -> &[ManagementConfigOption] {
        &self.config_options
    }

    /// The Agent has no account, so what it offers is not what the user has.
    pub(crate) fn signed_out(&self) -> bool {
        self.signed_out
    }

    fn refresh_legacy_model(&mut self) {
        self.config_options
            .retain(|option| option.id != acp::MANAGEMENT_LEGACY_MODEL_ID);
        if self
            .config_options
            .iter()
            .any(|option| option.category == "model")
        {
            // The standardized model selector always wins over the deprecated one.
            self.legacy_model = None;
            return;
        }
        if let Some(model) = &self.legacy_model {
            if model
                .options
                .iter()
                .any(|choice| choice.value == model.current_value)
            {
                self.config_options.push(model.clone());
            }
        }
    }

    fn observe_config_snapshot(&mut self, result: &Value) {
        if let Some(options) = result.get("configOptions").filter(|v| v.is_array()) {
            self.config_options =
                acp::management_config_options_for_provider(options, self.provider);
        }
        if let Some(signed_out) = result["_meta"][management_native::SIGNED_OUT].as_bool() {
            self.signed_out = signed_out;
        }
        if let Some(models) = result.get("models") {
            self.legacy_model = acp::management_legacy_model(models);
        }
        self.refresh_legacy_model();
    }

    fn observe_config_update(&mut self, update: &Value) {
        match update["sessionUpdate"].as_str() {
            Some("config_option_update") => self.observe_config_snapshot(update),
            Some("current_model_update") => {
                if let (Some(model), Some(current)) =
                    (&mut self.legacy_model, update["currentModelId"].as_str())
                {
                    // A newly reported but unadvertised value must not leave a stale picker.
                    model.current_value = model
                        .options
                        .iter()
                        .find(|choice| choice.value == current)
                        .map(|choice| choice.value.clone())
                        .unwrap_or_default();
                    self.refresh_legacy_model();
                }
            }
            _ => {}
        }
    }

    /// Return early setup updates, including replay when loading. Never silently
    /// create a fresh session if the requested native session fails to load.
    pub async fn open(
        &mut self,
        cwd: &Path,
        servers: &[StdioMcpServer],
        resume: Option<&str>,
    ) -> Result<Vec<Value>, AcpError> {
        if self.failed || self.session_id.is_some() {
            return Err(AcpError::InvalidState);
        }
        let id = self.request_id()?;
        let request = match resume {
            Some(session) => acp::load_session(id, &self.capabilities, session, cwd, servers)?,
            None => acp::new_session(id, cwd, servers)?,
        };
        // A failed/cancelled open has an unknown remote state; reconnect instead.
        self.failed = true;
        let (result, updates) = timeout(SETUP_TIMEOUT, async {
            self.wire.send(&request).await?;
            await_setup_response(&mut self.wire, id, true).await
        })
        .await
        .map_err(|_| AcpError::Timeout)??;
        let session_id = match resume {
            Some(session) => {
                if result.get("sessionId").is_some()
                    && result["sessionId"].as_str() != Some(session)
                {
                    return Err(unexpected("open answered for another session"));
                }
                session.to_owned()
            }
            None => acp::session_from_result(&result)?,
        };
        if updates.iter().any(|(sid, _)| sid != &session_id) {
            return Err(unexpected("setup update for another session"));
        }
        for (_, update) in &updates {
            self.observe_config_update(update);
        }
        self.observe_config_snapshot(&result);
        self.session_id = Some(session_id);
        self.failed = false;
        Ok(updates.into_iter().map(|(_, update)| update).collect())
    }

    /// Set a provider-advertised option on the current native conversation.
    /// A successful write is not confirmation: inspect the response snapshot.
    pub async fn set_config_option(
        &mut self,
        config_id: &str,
        value: &str,
    ) -> Result<(bool, Vec<Value>), AcpError> {
        if self.failed
            || self.works()
            || self.steers.begins()
            || !self.pending_permissions.is_empty()
            || !acp::management_config_allows(&self.config_options, config_id, value)
        {
            return Err(AcpError::InvalidState);
        }
        let session = self.session_id.clone().ok_or(AcpError::InvalidState)?;
        let id = self.request_id()?;
        let legacy = config_id == acp::MANAGEMENT_LEGACY_MODEL_ID;
        let request = if legacy {
            acp::set_management_legacy_model(id, &session, value)?
        } else {
            acp::set_management_config_option(id, &session, config_id, value)?
        };
        self.failed = true;
        let mut asked = Vec::new();
        let (result, updates) = timeout(SETUP_TIMEOUT, async {
            self.wire.send(&request).await?;
            let asked = self.native.then_some(&mut asked);
            await_bounded_response(&mut self.wire, id, true, asked).await
        })
        .await
        .map_err(|_| AcpError::Timeout)??;
        if updates.iter().any(|(sid, _)| sid != &session) {
            return Err(unexpected("option update for another session"));
        }
        for (_, update) in &updates {
            self.observe_config_update(update);
        }
        let confirmed = match result {
            Ok(result) => {
                self.observe_config_snapshot(&result);
                // Legacy set_model has an empty success response by design.
                // An explicit model notification or snapshot takes precedence.
                let model_observed = result.get("models").is_some()
                    || updates
                        .iter()
                        .any(|(_, update)| update["sessionUpdate"] == "current_model_update");
                if legacy && result.is_object() && !model_observed {
                    if let Some(model) = &mut self.legacy_model {
                        if model.options.iter().any(|choice| choice.value == value) {
                            model.current_value = value.to_owned();
                        }
                    }
                    self.refresh_legacy_model();
                }
                self.config_options.iter().any(|option| {
                    (option.id == config_id || (legacy && option.category == "model"))
                        && option.current_value == value
                })
            }
            Err(_) => false,
        };
        self.failed = false;
        let updates = self.set_aside(session, updates);
        self.missed.extend(asked);
        Ok((confirmed, updates))
    }

    /// Apply the provider's preferred mode to a new session only when the
    /// agent advertises the exact native configuration value.
    pub async fn apply_preferred_management_mode(
        &mut self,
    ) -> Result<(bool, Vec<Value>), AcpError> {
        let Some(preferred) = self
            .provider
            .and_then(ManagementProvider::preferred_management_mode)
        else {
            return Ok((true, Vec::new()));
        };
        let Some(option) = self.config_options.iter().find(|option| {
            option.id == "mode"
                && option.category == "mode"
                && option
                    .options
                    .iter()
                    .any(|choice| choice.value == preferred)
        }) else {
            return Ok((false, Vec::new()));
        };
        if option.current_value == preferred {
            return Ok((true, Vec::new()));
        }
        self.set_config_option("mode", preferred).await
    }

    /// Vibe's own extension; the session must already be open.
    pub async fn read_vibe_account(&mut self) -> Result<Value, AcpError> {
        if self.failed
            || self.prompt_id.is_some()
            || self.provider != Some(ManagementProvider::Vibe)
        {
            return Err(AcpError::InvalidState);
        }
        let id = self.request_id()?;
        let session = self.session_id.as_deref().ok_or(AcpError::InvalidState)?;
        let request = json!({"jsonrpc":"2.0","id":id,"method":"_account/read","params":{"sessionId":session}});
        self.failed = true;
        let (account, _) = timeout(SETUP_TIMEOUT, async {
            self.wire.send(&request).await?;
            await_setup_response(&mut self.wire, id, true).await
        })
        .await
        .map_err(|_| AcpError::Timeout)??;
        self.failed = false;
        Ok(account)
    }

    pub async fn start_prompt(&mut self, text: &str) -> Result<(), AcpError> {
        self.start_prompt_with(text, Vec::new()).await
    }

    pub async fn start_prompt_with(
        &mut self,
        text: &str,
        extra: Vec<Value>,
    ) -> Result<(), AcpError> {
        if self.failed || self.works() || self.steers.begins() {
            return Err(AcpError::InvalidState);
        }
        let id = self.request_id()?;
        let session = self.session_id.as_deref().ok_or(AcpError::InvalidState)?;
        let request = acp::prompt(id, session, text, extra)?;
        self.failed = true;
        self.wire.send(&request).await?;
        self.prompt_id = Some(id);
        self.cancelling = false;
        self.failed = false;
        Ok(())
    }

    /// Call before the conversation is opened. Agents without the feature are
    /// not asked for anything.
    pub async fn want_suggestions(&mut self) -> Result<(), AcpError> {
        self.suggests = true;
        if self.native {
            let wanted = json!({"jsonrpc":"2.0","method":crate::management_native::SUGGEST});
            self.wire.send(&wanted).await?;
        }
        Ok(())
    }

    pub fn suggests(&self) -> bool {
        self.suggests
    }

    /// Claude Code sends its suggestion by itself after a turn. Grok waits for
    /// this request, which is an extension of its own.
    pub async fn ask_suggestion(&mut self) -> Result<(), AcpError> {
        let session = self.session_id.as_deref().filter(|_| {
            self.suggests
                && !self.failed
                && !self.works()
                && self.provider == Some(ManagementProvider::Grok)
        });
        let Some(session) = session else {
            return Ok(());
        };
        self.suggestion += 1;
        let request = json!({"jsonrpc":"2.0","id":format!("{SUGGESTION_ID}{}", self.suggestion),
            "method":"_x.ai/suggestPrompt",
            "params":{"sessionId":session,"generation":self.suggestion}});
        self.wire.send(&request).await
    }

    #[cfg(test)]
    pub(crate) fn test_as_native(&mut self) {
        self.native = true;
    }

    /// Only for a program that can exchange its tools. The conversation goes on
    /// meanwhile, and the answer comes as `AcpEvent::ToolsRenewed`.
    pub async fn renew_tools(&mut self, servers: &[acp::StdioMcpServer]) -> Result<(), AcpError> {
        if self.failed || !self.native {
            return Err(AcpError::InvalidState);
        }
        let id = format!("{RENEWAL_ID}{}", uuid::Uuid::new_v4());
        let request = json!({"jsonrpc":"2.0","id":id,
            "method":crate::management_native::RENEW_TOOLS,"params":{"mcpServers":servers}});
        self.failed = true;
        self.wire.send(&request).await?;
        self.failed = false;
        self.renewal = Some(id);
        Ok(())
    }

    /// Only for a program that takes a message while it works. Without a
    /// running turn the message starts one.
    pub async fn join_prompt(&mut self, text: &str, extra: Vec<Value>) -> Result<(), AcpError> {
        if !self.native {
            return self.steer(text, extra).await;
        }
        if self.failed {
            return Err(AcpError::InvalidState);
        }
        let id = self.request_id()?;
        let session = self.session_id.as_deref().ok_or(AcpError::InvalidState)?;
        let request = acp::prompt(id, session, text, extra)?;
        self.failed = true;
        self.wire.send(&request).await?;
        if self.works() {
            self.waiting.push_back(id);
        } else {
            self.prompt_id = Some(id);
            self.cancelling = false;
        }
        self.failed = false;
        Ok(())
    }

    pub async fn answer_permission(
        &mut self,
        id: &Value,
        selected: Option<&str>,
    ) -> Result<(), AcpError> {
        if self.failed || self.cancelling {
            return Err(AcpError::InvalidState);
        }
        let index = self
            .pending_permissions
            .iter()
            .position(|(pending, _)| pending == id)
            .ok_or(AcpError::InvalidState)?;
        let response = acp::permission_response(id, &self.pending_permissions[index].1, selected)?;
        self.failed = true;
        self.wire.send(&response).await?;
        self.pending_permissions.remove(index);
        self.failed = false;
        Ok(())
    }

    pub async fn cancel(&mut self) -> Result<(), AcpError> {
        if self.failed || !self.works() && !self.steers.begins() {
            return Err(AcpError::InvalidState);
        }
        if self.cancelling {
            return Ok(());
        }
        let mut request = acp::cancel(self.session_id.as_deref().ok_or(AcpError::InvalidState)?)?;
        if self.native {
            // The program may just have begun something else.
            request["params"]["requestId"] = json!(self.prompt_id);
        }
        self.failed = true;
        self.wire.send(&request).await?;
        for (id, params) in &self.pending_permissions {
            self.wire
                .send(&acp::permission_response(id, params, None)?)
                .await?;
        }
        self.pending_permissions.clear();
        self.cancelling = true;
        self.failed = false;
        Ok(())
    }

    /// Cancel an in-flight prompt, if any, before closing stdin. Never
    /// approve a pending permission while shutting down.
    pub async fn prepare_shutdown(&mut self) -> Result<(), AcpError> {
        if !self.failed && self.works() {
            self.cancel().await?;
        }
        Ok(())
    }

    /// Read only; safe to cancel in the Host's select! while waiting.
    pub async fn receive_message(&mut self) -> Result<Incoming, AcpError> {
        if self.failed {
            return Err(AcpError::Failed);
        }
        if let Some(message) = self.missed.pop_front() {
            return Ok(message);
        }
        if let Some(message) = self.steers.overdue() {
            return Ok(message);
        }
        match self.wire.receive().await {
            Ok(message) => Ok(message),
            Err(e) => {
                self.failed = true;
                Err(e)
            }
        }
    }

    /// Handle an already-received message. Finish all writes before polling
    /// the next UI action, so an unsupported RPC acknowledgement cannot be
    /// partially sent by cancellation of a select! branch.
    pub async fn handle_message(
        &mut self,
        message: Incoming,
    ) -> Result<Option<AcpEvent>, AcpError> {
        if self.failed {
            return Err(AcpError::Failed);
        }
        match message {
            Incoming::SessionUpdate { session_id, update } => {
                if self.session_id.as_deref() != Some(session_id.as_str()) {
                    self.failed = true;
                    return Err(unexpected("live update for another session"));
                }
                if let Some(event) = self.own_turn(&update) {
                    return Ok(event);
                }
                self.observe_config_update(&update);
                return Ok(Some(AcpEvent::Update(update)));
            }
            Incoming::PermissionRequest {
                id,
                session_id,
                params,
            } => {
                if self
                    .pending_permissions
                    .iter()
                    .any(|(pending, _)| pending == &id)
                {
                    self.failed = true;
                    return Err(unexpected("permission asked twice"));
                }
                if self.session_id.as_deref() != Some(session_id.as_str())
                    || !self.works()
                    || self.cancelling
                    || self.pending_permissions.len() >= MAX_PENDING_PERMISSIONS
                {
                    self.wire
                        .send(&acp::permission_response(&id, &params, None)?)
                        .await?;
                    return Ok(None);
                }
                self.pending_permissions.push((id.clone(), params.clone()));
                return Ok(Some(AcpEvent::Permission { id, params }));
            }
            Incoming::UnsupportedRequest { id, .. } => {
                self.wire.send(&acp::unsupported_response(&id)?).await?;
            }
            Incoming::Notification { .. } => {}
            Incoming::Response { id, result } if answers_suggestion(&id) => {
                let newest = id == json!(format!("{SUGGESTION_ID}{}", self.suggestion));
                let text = result.ok().map(|answer| answer["suggestion"].clone());
                return Ok(text
                    .filter(|text| newest && text.is_string())
                    .map(|text| AcpEvent::Update(suggestion_update(&text))));
            }
            Incoming::Response { id, result }
                if id.as_str().is_some_and(|id| id.starts_with(RENEWAL_ID)) =>
            {
                if self.renewal.as_deref() != id.as_str() {
                    return Ok(None);
                }
                self.renewal = None;
                let now = match result.as_ref().ok().and_then(|r| r["tools"].as_str()) {
                    Some(management_native::TOOLS_NEW) => ToolsNow::New,
                    Some(management_native::TOOLS_FORMER) => ToolsNow::Former,
                    _ => ToolsNow::Missing,
                };
                return Ok(Some(AcpEvent::ToolsRenewed(now)));
            }
            Incoming::Response { id, .. }
                if id.as_u64().is_some_and(|id| self.strays.contains(&id)) => {}
            Incoming::Response { id, result } => {
                if let Some(event) = self.steer_answered(&id, &result).await? {
                    return Ok(event);
                }
                if let Some(at) = self.waiting.iter().position(|w| json!(w) == id) {
                    self.waiting.remove(at);
                    if result.is_ok_and(|r| r["stopReason"] == crate::management_native::JOINED) {
                        return Ok(Some(AcpEvent::Joined(at)));
                    }
                    self.failed = true;
                    return Err(unexpected("waiting message answered before its turn"));
                }
                if self.prompt_id.map(|expected| json!(expected)).as_ref() != Some(&id)
                    || (!self.pending_permissions.is_empty() && !self.native)
                {
                    self.failed = true;
                    return Err(unexpected("response without a request"));
                }
                // A vendor program can settle its own question and go on.
                self.pending_permissions.clear();
                self.prompt_id = self.waiting.pop_front();
                self.cancelling = false;
                self.next_steer().await?;
                match result {
                    Ok(value) => {
                        if let Some(reason) = value["stopReason"].as_str() {
                            return Ok(Some(AcpEvent::PromptFinished {
                                stop_reason: reason.to_owned(),
                            }));
                        }
                        self.failed = true;
                        return Err(unexpected("turn without a stop reason"));
                    }
                    Err(error) => {
                        return Ok(Some(AcpEvent::PromptRejected {
                            code: error["code"].as_i64().unwrap_or(-32603),
                            quota_exhausted: quota_exhausted(&error),
                        }))
                    }
                }
            }
        }
        Ok(None)
    }

    /// The prompt is finished only on its matching response.
    #[cfg(test)]
    pub async fn next_event(&mut self) -> Result<AcpEvent, AcpError> {
        loop {
            let message = self.receive_message().await?;
            if let Some(event) = self.handle_message(message).await? {
                return Ok(event);
            }
        }
    }
}

/// Only the error of the matching RPC counts. Neither an assistant's words
/// nor HTTP 429 alone distinguish exhausted credit from transient throttling.
pub(crate) fn quota_exhausted(error: &Value) -> bool {
    let exhausted = |s: &str| {
        let s = s.trim().to_ascii_lowercase();
        matches!(
            s.as_str(),
            "quota_exhausted"
                | "insufficient_quota"
                | "usage_limit_reached"
                | "usagelimitexceeded"
                | "quota_exceeded"
                | "billing_hard_limit_reached"
        ) || [
            "you've hit your usage limit",
            "you have reached your usage limit",
            "you have exceeded your current quota",
            "you exceeded your current quota",
            "you've hit your limit",
            "quota exhausted",
            "usage limit reached",
            "credit balance is too low",
        ]
        .iter()
        .any(|prefix| s.starts_with(prefix))
    };
    [
        "/code",
        "/type",
        "/message",
        "/data/code",
        "/data/type",
        "/data/error/code",
        "/error/type",
        "/codexErrorInfo",
        "/result",
        "/errors/0",
    ]
    .iter()
    .filter_map(|path| error.pointer(path)?.as_str())
    .any(exhausted)
}

/// The person only reads that the reply was unexpected; the log says which rule
/// it broke, never what the Agent sent.
fn unexpected(reason: &'static str) -> AcpError {
    tracing::warn!(reason, "ACP adapter broke the protocol");
    AcpError::UnexpectedResponse
}

/// What an Agent expects the user to write next.
pub(crate) fn suggestion_update(text: &Value) -> Value {
    json!({"sessionUpdate":"prompt_suggestion","suggestion":text})
}

async fn await_setup_response<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    wire: &mut AcpWire<R, W>,
    id: u64,
    accept_updates: bool,
) -> Result<(Value, Vec<(String, Value)>), AcpError> {
    let (result, updates) = await_bounded_response(wire, id, accept_updates, None).await?;
    let value =
        result.map_err(|error| AcpError::Remote(error["code"].as_i64().unwrap_or(-32603)))?;
    Ok((value, updates))
}

async fn await_bounded_response<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    wire: &mut AcpWire<R, W>,
    id: u64,
    accept_updates: bool,
    // Takes what a turn of the program itself asks, which began meanwhile.
    mut asked: Option<&mut Vec<Incoming>>,
) -> Result<(Result<Value, Value>, Vec<(String, Value)>), AcpError> {
    let mut updates = Vec::new();
    let mut update_bytes = 0usize;
    loop {
        match wire.receive().await? {
            Incoming::Response { id: actual, result } if actual == json!(id) => {
                return Ok((result, updates));
            }
            Incoming::SessionUpdate { session_id, update } if accept_updates => {
                update_bytes += serde_json::to_vec(&update)
                    .map_err(|_| acp::ProtocolError::InvalidJson)?
                    .len();
                if updates.len() >= MAX_SETUP_UPDATES || update_bytes > MAX_SETUP_UPDATE_BYTES {
                    return Err(AcpError::ReplayLimit);
                }
                updates.push((session_id, update));
            }
            Incoming::UnsupportedRequest { id, .. } => {
                wire.send(&acp::unsupported_response(&id)?).await?
            }
            message @ Incoming::PermissionRequest { .. }
                if asked.is_some() && own_turns::began(&updates) =>
            {
                asked.as_mut().expect("just checked").push(message);
            }
            Incoming::PermissionRequest { id, params, .. } => {
                wire.send(&acp::permission_response(&id, &params, None)?)
                    .await?
            }
            Incoming::Notification { .. } => {}
            Incoming::Response { id, .. } if answers_suggestion(&id) => {}
            Incoming::Response { .. } => {
                return Err(unexpected("setup response without a request"))
            }
            Incoming::SessionUpdate { .. } => return Err(unexpected("update before a session")),
        }
    }
}

type AgentReader = Box<dyn AsyncRead + Send + Sync + Unpin>;
type AgentWriter = Box<dyn AsyncWrite + Send + Sync + Unpin>;

/// Child ownership remains with the future Host manager, not the UI. The
/// executable must already have been resolved/approved by trusted settings.
pub struct AcpProcess {
    pub session: AcpSession<AgentReader, AgentWriter>,
    owner: Owner,
}

enum Owner {
    Adapter(Box<Child>),
    Native(Bridge),
}

impl Owner {
    async fn ended(&mut self) -> Result<ShutdownOutcome, AcpError> {
        match self {
            Self::Adapter(child) => Ok(if child.wait().await?.success() {
                ShutdownOutcome::Graceful
            } else {
                ShutdownOutcome::ExitedWithError
            }),
            Self::Native(bridge) => bridge.finished().await,
        }
    }
}

/// A global Agent process never inherits a Terminal Agent's proof.
pub(crate) fn forget_terminal(command: &mut Command) {
    for key in [
        "ALERA_MCP_UI_TOKEN",
        "ALERA_TERMINAL_HANDLE",
        "ALERA_WORKSPACE_ID",
        "ALERA_PROJECT_ID",
        "ALERA_MANAGEMENT_MCP_TOKEN",
        "ALERA_MANAGEMENT_MCP_GENERATION",
        crate::management_mcp::COMPAT_ENV,
        crate::management_mcp::TOOLS_ENV,
        crate::management_mcp_guide::CALLER_ENV,
        crate::management_mcp_guide::LOADS_FIRST_ENV,
        "ALERA_RUNTIME_DIR",
    ] {
        command.env_remove(key);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShutdownOutcome {
    Graceful,
    ExitedWithError,
    Forced,
}
impl ShutdownOutcome {
    pub fn wire(self) -> &'static str {
        match self {
            Self::Graceful => "graceful",
            Self::ExitedWithError => "exitedWithError",
            Self::Forced => "forced",
        }
    }
}

impl AcpProcess {
    pub async fn spawn(
        provider: ManagementProvider,
        executable: &Path,
        cwd: &Path,
        version: &str,
    ) -> Result<Self, AcpError> {
        Self::spawn_with_environment(provider, executable, cwd, version, &BTreeMap::new()).await
    }

    /// `arguments` follow those of the preset.
    pub async fn spawn_with_arguments(
        provider: ManagementProvider,
        executable: &Path,
        cwd: &Path,
        version: &str,
        // Options of the program itself, which go before the ACP subcommand.
        options: &[String],
        arguments: &[String],
    ) -> Result<Self, AcpError> {
        Self::spawn_adapter(
            provider,
            executable,
            cwd,
            version,
            &BTreeMap::new(),
            options,
            arguments,
        )
        .await
    }

    /// `environment` is applied before Alera's own values are removed.
    pub async fn spawn_with_environment(
        provider: ManagementProvider,
        executable: &Path,
        cwd: &Path,
        version: &str,
        environment: &BTreeMap<String, String>,
    ) -> Result<Self, AcpError> {
        Self::spawn_adapter(provider, executable, cwd, version, environment, &[], &[]).await
    }

    async fn spawn_adapter(
        provider: ManagementProvider,
        executable: &Path,
        cwd: &Path,
        version: &str,
        environment: &BTreeMap<String, String>,
        options: &[String],
        arguments: &[String],
    ) -> Result<Self, AcpError> {
        if !executable.is_absolute() || !executable.is_file() || !cwd.is_absolute() || !cwd.is_dir()
        {
            return Err(AcpError::InvalidLaunch);
        }
        let preset = provider.launch_preset();
        let mut command = Command::new(executable);
        command
            .args(options)
            .args(preset.arguments)
            .args(arguments)
            .envs(environment)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        forget_terminal(&mut command);
        #[cfg(windows)]
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
        let mut child = command.spawn()?;
        let stdout = child.stdout.take().ok_or(AcpError::Closed)?;
        let stdin = child.stdin.take().ok_or(AcpError::Closed)?;
        let (reader, writer): (AgentReader, AgentWriter) = (Box::new(stdout), Box::new(stdin));
        let mut session = AcpSession::initialize(AcpWire::new(reader, writer), version).await?;
        session.provider = Some(provider);
        session.steers.way = Steering::of(provider, &session.initialization);
        Ok(Self {
            session,
            owner: Owner::Adapter(Box::new(child)),
        })
    }

    pub(crate) async fn launch(
        provider: ManagementProvider,
        launch: &Launch,
        cwd: &Path,
        version: &str,
        probe: bool,
        kept: Option<Kept>,
    ) -> Result<Self, AcpError> {
        if launch.connection == ManagementConnection::Acp && kept.is_none() {
            return Self::spawn(provider, &launch.executable, cwd, version).await;
        }
        if !launch.executable.is_absolute() || !cwd.is_absolute() || !cwd.is_dir() {
            return Err(AcpError::InvalidLaunch);
        }
        let connected = management_native::connect(Connect {
            provider,
            connection: launch.connection,
            executable: launch.executable.clone(),
            cwd: cwd.to_owned(),
            version,
            probe,
            kept: kept.clone(),
        })?;
        let (reader, writer) = tokio::io::split(connected.stream);
        let (reader, writer): (AgentReader, AgentWriter) = (Box::new(reader), Box::new(writer));
        let mut session = AcpSession::initialize(AcpWire::new(reader, writer), version).await?;
        session.provider = Some(provider);
        session.native = launch.connection == ManagementConnection::Native;
        if !session.native {
            session.steers.way = Steering::of(provider, &session.initialization);
        }
        session.ledger = kept.map(|_| connected.ledger);
        Ok(Self {
            session,
            owner: Owner::Native(connected.bridge),
        })
    }

    /// Goes on with a program that ran while the Host was replaced. Returns
    /// what the owner of the conversation kept, or the link when it cannot be
    /// continued, so the program can be closed.
    pub(crate) fn resume(
        attached: Attached,
    ) -> Result<(Self, ManagementConnection, Value), WorkerLink> {
        let known = || {
            let restored = Ledger::restore(&attached.snapshot, attached.link.sender.clone())?;
            let saved: Saved = serde_json::from_value(restored.above.clone()).ok()?;
            let next_id = saved.session.next_id.checked_add(STRAY_REQUESTS)?;
            Some((restored, saved, next_id))
        };
        let Some((restored, saved, next_id)) = known() else {
            return Err(attached.link);
        };
        let Saved {
            session: saved,
            owner,
        } = saved;
        let connected = management_native::reconnect(restored.ledger, attached.link);
        let (reader, writer) = tokio::io::split(connected.stream);
        let (reader, writer): (AgentReader, AgentWriter) = (Box::new(reader), Box::new(writer));
        let mut wire = AcpWire::new(reader, writer);
        wire.progress = restored.progress;
        let session = AcpSession {
            wire,
            next_id,
            capabilities: saved.capabilities,
            initialization: Value::Null,
            session_id: saved.session_id,
            provider: Some(restored.provider),
            config_options: saved.config_options,
            signed_out: saved.signed_out,
            legacy_model: saved.legacy_model,
            prompt_id: saved.prompt_id,
            own: saved.own,
            missed: VecDeque::new(),
            waiting: saved.waiting,
            steers: saved.steers,
            cancelling: saved.cancelling,
            pending_permissions: saved.pending_permissions,
            native: restored.connection == ManagementConnection::Native,
            failed: false,
            suggests: saved.suggests,
            suggestion: saved.suggestion,
            renewal: None,
            ledger: Some(connected.ledger),
            strays: saved.next_id..next_id,
        };
        let process = Self {
            session,
            owner: Owner::Native(connected.bridge),
        };
        Ok((process, restored.connection, owner))
    }

    /// EOF gives the adapter time to persist its native conversation. Drain
    /// stdout while waiting so a full pipe cannot prevent exit. Neither
    /// replay nor RPCs are accepted after this point.
    pub async fn shutdown_gracefully(self, grace: Duration) -> Result<ShutdownOutcome, AcpError> {
        let Self { session, mut owner } = self;
        let AcpSession { wire, .. } = session;
        let AcpWire {
            mut reader,
            mut writer,
            ..
        } = wire;
        let _ = writer.shutdown().await;
        drop(writer);
        let waited = timeout(grace, async {
            let drain = async {
                let _ = tokio::io::copy(&mut reader, &mut tokio::io::sink()).await;
                std::future::pending::<()>().await;
            };
            tokio::select! {
                outcome = owner.ended() => outcome,
                _ = drain => unreachable!(),
            }
        })
        .await;
        match (waited, owner) {
            (Ok(outcome), _) => outcome,
            (Err(_), Owner::Adapter(mut child)) => {
                timeout(Duration::from_secs(2), child.kill())
                    .await
                    .map_err(|_| AcpError::Timeout)??;
                Ok(ShutdownOutcome::Forced)
            }
            // Dropping the bridge ends its program.
            (Err(_), Owner::Native(_)) => Ok(ShutdownOutcome::Forced),
        }
    }
}

fn probe_cleanup(outcome: Result<ShutdownOutcome, AcpError>) -> (&'static str, bool, &'static str) {
    match outcome {
        Ok(ShutdownOutcome::Graceful) => ("initialized", true, "graceful"),
        Ok(outcome) => ("initializedWithExitWarning", true, outcome.wire()),
        Err(_) => ("cleanupUnconfirmed", false, "unconfirmed"),
    }
}

/// Initialize-only capability check. Never create/load a conversation,
/// authenticate, register MCP servers or send a model prompt. Raw adapter
/// messages and stderr are not returned to the settings surface.
pub(crate) async fn probe_initialized_adapter(
    provider: ManagementProvider,
    launch: &Launch,
    cwd: &Path,
) -> Value {
    match AcpProcess::launch(provider, launch, cwd, env!("CARGO_PKG_VERSION"), true, None).await {
        Ok(process) => {
            let caps = process.session.capabilities.clone();
            let sign_in = process.session.initialization["_meta"][SIGN_IN].clone();
            let (status, cleanup, outcome) =
                probe_cleanup(process.shutdown_gracefully(Duration::from_secs(10)).await);
            json!({"status":status,
                "handshakeVerified":true,"protocolVersion":acp::ACP_VERSION,
                "loadSession":caps.load_session,"mcpHttp":caps.mcp_http,"mcpSse":caps.mcp_sse,
                "sessionVerified":false,"promptVerified":false,"cleanupConfirmed":cleanup,
                "connection":launch.connection,"signIn":sign_in,"shutdownOutcome":outcome})
        }
        Err(error) => {
            let (status, code) = match error {
                AcpError::InvalidLaunch | AcpError::NoProgram(_) => ("adapterUnavailable", None),
                AcpError::Timeout => ("timeout", None),
                AcpError::Remote(code) => ("remoteError", Some(code)),
                AcpError::Protocol(acp::ProtocolError::UnsupportedVersion) => {
                    ("unsupportedProtocol", None)
                }
                AcpError::Protocol(_) | AcpError::UnexpectedResponse => ("invalidProtocol", None),
                AcpError::Closed => ("closed", None),
                _ => ("launchFailed", None),
            };
            json!({"status":status,"handshakeVerified":false,"remoteCode":code,"sessionVerified":false,"promptVerified":false})
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{duplex, split, AsyncBufReadExt, AsyncWriteExt};

    #[test]
    fn management_probe_distinguishes_cleanup_from_graceful_exit() {
        assert_eq!(
            probe_cleanup(Ok(ShutdownOutcome::Graceful)),
            ("initialized", true, "graceful")
        );
        assert_eq!(
            probe_cleanup(Ok(ShutdownOutcome::ExitedWithError)),
            ("initializedWithExitWarning", true, "exitedWithError")
        );
        assert_eq!(
            probe_cleanup(Ok(ShutdownOutcome::Forced)),
            ("initializedWithExitWarning", true, "forced")
        );
        assert_eq!(
            probe_cleanup(Err(AcpError::Timeout)),
            ("cleanupUnconfirmed", false, "unconfirmed")
        );
    }

    async fn read_request<R: AsyncRead + Unpin>(reader: &mut BufReader<R>) -> Value {
        let mut line = String::new();
        reader.read_line(&mut line).await.unwrap();
        serde_json::from_str(&line).unwrap()
    }

    async fn send_message<W: AsyncWrite + Unpin>(writer: &mut W, message: Value) {
        writer
            .write_all(format!("{}\n", message).as_bytes())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn a_turn_of_its_own_that_begins_while_the_model_changes_is_not_missed() {
        let configs = json!([{"id":"model","name":"Model","category":"model","type":"select",
            "currentValue":"a","options":[{"value":"a","name":"A"},{"value":"b","name":"B"}]}]);
        let (client, agent) = duplex(65536);
        let (read, write) = split(client);
        let (agent_read, mut agent_write) = split(agent);
        let mut agent_read = BufReader::new(agent_read);
        let mock = tokio::spawn(async move {
            let update = |update: Value| {
                json!({"jsonrpc":"2.0","method":"session/update",
                    "params":{"sessionId":"s","update":update}})
            };
            let init = read_request(&mut agent_read).await;
            let version = json!({"protocolVersion":1});
            let answer = json!({"jsonrpc":"2.0","id":init["id"],"result":version});
            send_message(&mut agent_write, answer).await;
            let new = read_request(&mut agent_read).await;
            let opened = json!({"sessionId":"s","configOptions":configs});
            let answer = json!({"jsonrpc":"2.0","id":new["id"],"result":opened});
            send_message(&mut agent_write, answer).await;
            let change = read_request(&mut agent_read).await;
            let own = json!({"sessionUpdate":management_native::OWN_TURN,"state":"began"});
            send_message(&mut agent_write, update(own)).await;
            let words = json!({"sessionUpdate":"agent_message_chunk",
                "content":{"type":"text","text":"Red."}});
            send_message(&mut agent_write, update(words)).await;
            let asks = json!({"jsonrpc":"2.0","id":"q","method":"session/request_permission",
                "params":{"sessionId":"s","toolCall":{"toolCallId":"t"},"options":[
                    {"optionId":"allow","name":"Allow Once","kind":"allow_once"}]}});
            send_message(&mut agent_write, asks).await;
            let mut changed = configs.clone();
            changed[0]["currentValue"] = json!("b");
            let result = json!({"configOptions":changed});
            let answer = json!({"jsonrpc":"2.0","id":change["id"],"result":result});
            send_message(&mut agent_write, answer).await;
            read_request(&mut agent_read).await
        });
        let mut client = AcpSession::initialize(AcpWire::new(read, write), "test")
            .await
            .unwrap();
        client.test_as_native();
        let folder = std::env::current_dir().unwrap();
        client.open(&folder, &[], None).await.unwrap();
        let (confirmed, now) = client.set_config_option("model", "b").await.unwrap();
        assert!(confirmed && now.is_empty());
        assert_eq!(client.next_event().await.unwrap(), AcpEvent::OwnTurn);
        let words = client.next_event().await.unwrap();
        assert!(matches!(words, AcpEvent::Update(_)));
        let asked = client.next_event().await.unwrap();
        assert!(matches!(asked, AcpEvent::Permission { .. }));
        client
            .answer_permission(&json!("q"), Some("allow"))
            .await
            .unwrap();
        let answer = mock.await.unwrap();
        assert_eq!(answer["result"]["outcome"]["optionId"], "allow");
    }

    #[tokio::test]
    async fn management_config_switch_preserves_native_session_and_requires_confirmation() {
        fn configs(current: &str) -> Value {
            json!([{"id":"model","name":"Model","category":"model","type":"select",
                "currentValue":current,"options":[{"value":"a","name":"A"},{"value":"b","name":"B"}]}])
        }
        let (client, agent) = duplex(65536);
        let (read, write) = split(client);
        let (agent_read, mut agent_write) = split(agent);
        let mut agent_read = BufReader::new(agent_read);
        let mock = tokio::spawn(async move {
            let init = read_request(&mut agent_read).await;
            send_message(
                &mut agent_write,
                json!({"jsonrpc":"2.0","id":init["id"],"result":{"protocolVersion":1}}),
            )
            .await;
            let new = read_request(&mut agent_read).await;
            assert_eq!(new["method"], "session/new");
            send_message(&mut agent_write, json!({"jsonrpc":"2.0","id":new["id"],"result":{"sessionId":"same-native","configOptions":configs("a")}})).await;
            let change = read_request(&mut agent_read).await;
            assert_eq!(change["method"], "session/set_config_option");
            assert_eq!(
                change["params"],
                json!({"sessionId":"same-native","configId":"model","value":"b"})
            );
            send_message(
                &mut agent_write,
                json!({"jsonrpc":"2.0","id":change["id"],"result":{"configOptions":configs("b")}}),
            )
            .await;
            let prompt = read_request(&mut agent_read).await;
            assert_eq!(prompt["method"], "session/prompt");
            assert_eq!(prompt["params"]["sessionId"], "same-native");
            send_message(
                &mut agent_write,
                json!({"jsonrpc":"2.0","id":prompt["id"],"result":{"stopReason":"end_turn"}}),
            )
            .await;
            let rejected = read_request(&mut agent_read).await;
            assert_eq!(rejected["params"]["value"], "a");
            send_message(&mut agent_write, json!({"jsonrpc":"2.0","id":rejected["id"],"error":{"code":-32602,"message":"Rejected"}})).await;
            send_message(&mut agent_write, json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"same-native","update":{"sessionUpdate":"config_option_update","configOptions":configs("a")}}})).await;
        });
        let mut client = AcpSession::initialize(AcpWire::new(read, write), "test")
            .await
            .unwrap();
        client
            .open(&std::env::current_dir().unwrap(), &[], None)
            .await
            .unwrap();
        assert_eq!(client.config_options()[0].current_value, "a");
        assert!(matches!(
            client.set_config_option("model", "invalid").await,
            Err(AcpError::InvalidState)
        ));
        assert!(client.set_config_option("model", "b").await.unwrap().0);
        assert_eq!(client.config_options()[0].current_value, "b");
        assert_eq!(client.session_id(), Some("same-native"));
        client.start_prompt("continue conversation").await.unwrap();
        assert!(matches!(
            client.set_config_option("model", "a").await,
            Err(AcpError::InvalidState)
        ));
        assert_eq!(
            client.next_event().await.unwrap(),
            AcpEvent::PromptFinished {
                stop_reason: "end_turn".into()
            }
        );
        assert!(!client.set_config_option("model", "a").await.unwrap().0);
        assert_eq!(client.config_options()[0].current_value, "b");
        assert!(matches!(
            client.next_event().await.unwrap(),
            AcpEvent::Update(_)
        ));
        assert_eq!(client.config_options()[0].current_value, "a");
        assert_eq!(client.session_id(), Some("same-native"));
        mock.await.unwrap();
    }

    #[tokio::test]
    async fn management_legacy_model_switch_preserves_session_and_native_updates() {
        let (client, agent) = duplex(65536);
        let (read, write) = split(client);
        let (agent_read, mut agent_write) = split(agent);
        let mut agent_read = BufReader::new(agent_read);
        let mock = tokio::spawn(async move {
            let init = read_request(&mut agent_read).await;
            send_message(
                &mut agent_write,
                json!({"jsonrpc":"2.0","id":init["id"],"result":{"protocolVersion":1}}),
            )
            .await;
            let new = read_request(&mut agent_read).await;
            send_message(&mut agent_write, json!({"jsonrpc":"2.0","id":new["id"],"result":{
                "sessionId":"legacy-native",
                "models":{"currentModelId":"a","availableModels":[{"modelId":"a","name":"A"},{"modelId":"b","name":"B"}]},
                "configOptions":[{"id":"effort","name":"Effort","category":"thought_level","type":"select","currentValue":"low","options":[{"value":"low","name":"Low"},{"value":"high","name":"High"}]}]
            }})).await;
            let change = read_request(&mut agent_read).await;
            assert_eq!(change["method"], "session/set_model");
            assert_eq!(
                change["params"],
                json!({"sessionId":"legacy-native","modelId":"b"})
            );
            send_message(
                &mut agent_write,
                json!({"jsonrpc":"2.0","id":change["id"],"result":{}}),
            )
            .await;
            let effort = read_request(&mut agent_read).await;
            assert_eq!(effort["method"], "session/set_config_option");
            assert_eq!(
                effort["params"],
                json!({"sessionId":"legacy-native","configId":"effort","value":"high"})
            );
            // Some adapters send the updated snapshot as a notification before
            // acknowledging the configuration request with an empty response.
            send_message(&mut agent_write, json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"legacy-native","update":{
                "sessionUpdate":"config_option_update",
                "configOptions":[{"id":"effort","name":"Effort","category":"thought_level","type":"select","currentValue":"high","options":[{"value":"low","name":"Low"},{"value":"high","name":"High"}]}]
            }}})).await;
            send_message(
                &mut agent_write,
                json!({"jsonrpc":"2.0","id":effort["id"],"result":{}}),
            )
            .await;
            let denied = read_request(&mut agent_read).await;
            assert_eq!(denied["params"]["modelId"], "a");
            send_message(&mut agent_write, json!({"jsonrpc":"2.0","id":denied["id"],"error":{"code":-32602,"message":"Rejected"}})).await;
            send_message(&mut agent_write, json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"legacy-native","update":{"sessionUpdate":"current_model_update","currentModelId":"a"}}})).await;
        });
        let mut client = AcpSession::initialize(AcpWire::new(read, write), "test")
            .await
            .unwrap();
        client
            .open(&std::env::current_dir().unwrap(), &[], None)
            .await
            .unwrap();
        let model_id = acp::MANAGEMENT_LEGACY_MODEL_ID;
        assert_eq!(client.config_options().len(), 2);
        assert!(matches!(
            client.set_config_option(model_id, "unknown").await,
            Err(AcpError::InvalidState)
        ));
        assert!(client.set_config_option(model_id, "b").await.unwrap().0);
        assert!(client.set_config_option("effort", "high").await.unwrap().0);
        assert_eq!(
            client
                .config_options()
                .iter()
                .find(|option| option.id == model_id)
                .unwrap()
                .current_value,
            "b"
        );
        assert!(!client.set_config_option(model_id, "a").await.unwrap().0);
        assert!(matches!(
            client.next_event().await.unwrap(),
            AcpEvent::Update(_)
        ));
        assert_eq!(
            client
                .config_options()
                .iter()
                .find(|option| option.id == model_id)
                .unwrap()
                .current_value,
            "a"
        );
        assert_eq!(client.session_id(), Some("legacy-native"));
        mock.await.unwrap();
    }

    #[tokio::test]
    async fn management_modern_model_selector_takes_precedence_over_legacy() {
        let (client, agent) = duplex(65536);
        let (read, write) = split(client);
        let (agent_read, mut agent_write) = split(agent);
        let mut agent_read = BufReader::new(agent_read);
        let mock = tokio::spawn(async move {
            let init = read_request(&mut agent_read).await;
            send_message(
                &mut agent_write,
                json!({"jsonrpc":"2.0","id":init["id"],"result":{"protocolVersion":1}}),
            )
            .await;
            let new = read_request(&mut agent_read).await;
            send_message(&mut agent_write, json!({"jsonrpc":"2.0","id":new["id"],"result":{
                "sessionId":"modern-native",
                "models":{"currentModelId":"old","availableModels":[{"modelId":"old","name":"Old"}]},
                "configOptions":[{"id":"model","name":"Model","category":"model","type":"select","currentValue":"a","options":[{"value":"a","name":"A"},{"value":"b","name":"B"}]}]
            }})).await;
            let change = read_request(&mut agent_read).await;
            assert_eq!(change["method"], "session/set_config_option");
            assert_eq!(
                change["params"],
                json!({"sessionId":"modern-native","configId":"model","value":"b"})
            );
            send_message(
                &mut agent_write,
                json!({"jsonrpc":"2.0","id":change["id"],"result":{}}),
            )
            .await;
        });
        let mut client = AcpSession::initialize(AcpWire::new(read, write), "test")
            .await
            .unwrap();
        client
            .open(&std::env::current_dir().unwrap(), &[], None)
            .await
            .unwrap();
        assert_eq!(client.config_options().len(), 1);
        assert_eq!(client.config_options()[0].id, "model");
        assert!(matches!(
            client
                .set_config_option(acp::MANAGEMENT_LEGACY_MODEL_ID, "old")
                .await,
            Err(AcpError::InvalidState)
        ));
        // Without a new state snapshot, a modern empty ACK is not readback.
        assert!(!client.set_config_option("model", "b").await.unwrap().0);
        assert_eq!(client.config_options()[0].current_value, "a");
        assert_eq!(client.config_options()[0].options.len(), 2);
        mock.await.unwrap();
    }

    #[tokio::test]
    async fn management_devin_smart_default_uses_native_config_and_preserves_session() {
        fn config(current: &str) -> Value {
            json!([{"id":"mode","name":"Mode","category":"mode","type":"select",
                "currentValue":current,"options":[{"value":"accept-edits","name":"Code"},{"value":"smart","name":"Smart"}]}])
        }
        let (client, agent) = duplex(65536);
        let (read, write) = split(client);
        let (agent_read, mut agent_write) = split(agent);
        let mut agent_read = BufReader::new(agent_read);
        let mock = tokio::spawn(async move {
            let init = read_request(&mut agent_read).await;
            send_message(
                &mut agent_write,
                json!({"jsonrpc":"2.0","id":init["id"],"result":{"protocolVersion":1}}),
            )
            .await;
            let new = read_request(&mut agent_read).await;
            assert_eq!(new["method"], "session/new");
            send_message(&mut agent_write, json!({"jsonrpc":"2.0","id":new["id"],"result":{"sessionId":"devin-native","configOptions":config("accept-edits")}})).await;
            let change = read_request(&mut agent_read).await;
            assert_eq!(change["method"], "session/set_config_option");
            assert_eq!(
                change["params"],
                json!({"sessionId":"devin-native","configId":"mode","value":"smart"})
            );
            send_message(&mut agent_write, json!({"jsonrpc":"2.0","id":change["id"],"result":{"configOptions":config("smart")}})).await;
            let next = read_request(&mut agent_read).await;
            assert_eq!(next["method"], "session/prompt");
            assert_eq!(next["params"]["sessionId"], "devin-native");
            send_message(
                &mut agent_write,
                json!({"jsonrpc":"2.0","id":next["id"],"result":{"stopReason":"end_turn"}}),
            )
            .await;
        });
        let mut client = AcpSession::initialize(AcpWire::new(read, write), "test")
            .await
            .unwrap();
        client.provider = Some(ManagementProvider::Devin);
        client
            .open(&std::env::current_dir().unwrap(), &[], None)
            .await
            .unwrap();
        assert_eq!(client.config_options()[0].current_value, "accept-edits");
        assert!(client.apply_preferred_management_mode().await.unwrap().0);
        assert_eq!(client.config_options()[0].current_value, "smart");
        assert!(client.apply_preferred_management_mode().await.unwrap().0);
        client.start_prompt("continue").await.unwrap();
        assert!(matches!(
            client.next_event().await.unwrap(),
            AcpEvent::PromptFinished { .. }
        ));
        mock.await.unwrap();
    }

    #[tokio::test]
    async fn management_antigravity_auto_default_uses_native_config_and_preserves_session() {
        fn config(current: &str) -> Value {
            json!([{"id":"mode","name":"Mode","category":"mode","type":"select",
                "currentValue":current,"options":[{"value":"default","name":"Default"},{"value":"auto","name":"Auto"},{"value":"plan","name":"Plan"}]}])
        }
        let (client, agent) = duplex(65536);
        let (read, write) = split(client);
        let (agent_read, mut agent_write) = split(agent);
        let mut agent_read = BufReader::new(agent_read);
        let mock = tokio::spawn(async move {
            let init = read_request(&mut agent_read).await;
            send_message(
                &mut agent_write,
                json!({"jsonrpc":"2.0","id":init["id"],"result":{"protocolVersion":1}}),
            )
            .await;
            let new = read_request(&mut agent_read).await;
            assert_eq!(new["method"], "session/new");
            send_message(&mut agent_write, json!({"jsonrpc":"2.0","id":new["id"],"result":{"sessionId":"agy-native","configOptions":config("default")}})).await;
            let change = read_request(&mut agent_read).await;
            assert_eq!(change["method"], "session/set_config_option");
            assert_eq!(
                change["params"],
                json!({"sessionId":"agy-native","configId":"mode","value":"auto"})
            );
            send_message(&mut agent_write, json!({"jsonrpc":"2.0","id":change["id"],"result":{"configOptions":config("auto")}})).await;
            let next = read_request(&mut agent_read).await;
            assert_eq!(next["method"], "session/prompt");
            assert_eq!(next["params"]["sessionId"], "agy-native");
            send_message(
                &mut agent_write,
                json!({"jsonrpc":"2.0","id":next["id"],"result":{"stopReason":"end_turn"}}),
            )
            .await;
        });
        let mut client = AcpSession::initialize(AcpWire::new(read, write), "test")
            .await
            .unwrap();
        client.provider = Some(ManagementProvider::Antigravity);
        client
            .open(&std::env::current_dir().unwrap(), &[], None)
            .await
            .unwrap();
        assert_eq!(client.config_options()[0].current_value, "default");
        assert!(client.apply_preferred_management_mode().await.unwrap().0);
        assert_eq!(client.config_options()[0].current_value, "auto");
        assert!(client.apply_preferred_management_mode().await.unwrap().0);
        client.start_prompt("continue").await.unwrap();
        assert!(matches!(
            client.next_event().await.unwrap(),
            AcpEvent::PromptFinished { .. }
        ));
        mock.await.unwrap();
    }

    #[tokio::test]
    async fn grok_is_asked_for_a_suggestion_and_a_late_answer_harms_nothing() {
        let (client, agent) = duplex(65536);
        let (read, write) = split(client);
        let (agent_read, mut agent_write) = split(agent);
        let mut agent_read = BufReader::new(agent_read);
        let mock = tokio::spawn(async move {
            let init = read_request(&mut agent_read).await;
            send_message(
                &mut agent_write,
                json!({"jsonrpc":"2.0","id":init["id"],"result":{"protocolVersion":1}}),
            )
            .await;
            let new = read_request(&mut agent_read).await;
            send_message(
                &mut agent_write,
                json!({"jsonrpc":"2.0","id":new["id"],"result":{"sessionId":"g"}}),
            )
            .await;
            let old = read_request(&mut agent_read).await;
            assert_eq!(old["method"], "_x.ai/suggestPrompt");
            assert_eq!(old["params"], json!({"sessionId":"g","generation":1}));
            let new = read_request(&mut agent_read).await;
            for (id, text) in [(&old["id"], "Late"), (&new["id"], "Next")] {
                send_message(
                    &mut agent_write,
                    json!({"jsonrpc":"2.0","id":id,"result":{"suggestion":text}}),
                )
                .await;
            }
            let last = read_request(&mut agent_read).await;
            send_message(
                &mut agent_write,
                json!({"jsonrpc":"2.0","id":last["id"],"error":{"code":-32601,"message":"No"}}),
            )
            .await;
            let prompt = read_request(&mut agent_read).await;
            send_message(
                &mut agent_write,
                json!({"jsonrpc":"2.0","id":prompt["id"],"result":{"stopReason":"end_turn"}}),
            )
            .await;
        });
        let mut client = AcpSession::initialize(AcpWire::new(read, write), "test")
            .await
            .unwrap();
        client.provider = Some(ManagementProvider::Grok);
        client
            .open(&std::env::current_dir().unwrap(), &[], None)
            .await
            .unwrap();
        // Nobody shows it, so nothing is sent.
        client.ask_suggestion().await.unwrap();
        client.want_suggestions().await.unwrap();
        client.ask_suggestion().await.unwrap();
        client.ask_suggestion().await.unwrap();
        let AcpEvent::Update(update) = client.next_event().await.unwrap() else {
            panic!("no suggestion");
        };
        assert_eq!(update["suggestion"], "Next");
        client.ask_suggestion().await.unwrap();
        client.start_prompt("go").await.unwrap();
        assert!(matches!(
            client.next_event().await.unwrap(),
            AcpEvent::PromptFinished { .. }
        ));
        mock.await.unwrap();
    }

    #[tokio::test]
    async fn structured_turn_permission_and_cancel() {
        let (client, agent) = duplex(65536);
        let (read, write) = split(client);
        let (agent_read, mut agent_write) = split(agent);
        let mut agent_read = BufReader::new(agent_read);
        let mock = tokio::spawn(async move {
            let init = read_request(&mut agent_read).await;
            assert_eq!(init["method"], "initialize");
            send_message(&mut agent_write, json!({"jsonrpc":"2.0","id":init["id"],"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":true}}})).await;
            let new = read_request(&mut agent_read).await;
            assert_eq!(new["method"], "session/new");
            send_message(
                &mut agent_write,
                json!({"jsonrpc":"2.0","id":new["id"],"result":{"sessionId":"manager-1"}}),
            )
            .await;
            let prompt = read_request(&mut agent_read).await;
            assert_eq!(prompt["params"]["prompt"][0]["text"], "hello");
            send_message(&mut agent_write, json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"manager-1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"hi"}}}})).await;
            send_message(&mut agent_write, json!({"jsonrpc":"2.0","id":"permission-1","method":"session/request_permission","params":{"sessionId":"manager-1","options":[{"optionId":"allow","kind":"allow_once","name":"Allow"}]}})).await;
            let cancellation = read_request(&mut agent_read).await;
            assert_eq!(cancellation["method"], "session/cancel");
            let permission = read_request(&mut agent_read).await;
            assert_eq!(permission["result"]["outcome"]["outcome"], "cancelled");
            send_message(
                &mut agent_write,
                json!({"jsonrpc":"2.0","id":prompt["id"],"result":{"stopReason":"cancelled"}}),
            )
            .await;
        });
        let mut client = AcpSession::initialize(AcpWire::new(read, write), "test")
            .await
            .unwrap();
        client
            .open(&std::env::current_dir().unwrap(), &[], None)
            .await
            .unwrap();
        assert_eq!(client.session_id(), Some("manager-1"));
        client.start_prompt("hello").await.unwrap();
        assert!(client.start_prompt("duplicate").await.is_err());
        assert!(matches!(
            client.next_event().await.unwrap(),
            AcpEvent::Update(_)
        ));
        assert!(matches!(
            client.next_event().await.unwrap(),
            AcpEvent::Permission { .. }
        ));
        client.prepare_shutdown().await.unwrap();
        client.prepare_shutdown().await.unwrap();
        assert_eq!(
            client.next_event().await.unwrap(),
            AcpEvent::PromptFinished {
                stop_reason: "cancelled".into()
            }
        );
        mock.await.unwrap();
    }

    // A real subprocess, with no provider or project data. Opt-in because
    // the test host must have Node installed.
    async fn shutdown_fixture(on_end: &str) -> AcpProcess {
        let script = format!(
            r#"let line='';process.stdin.setEncoding('utf8');
            process.stdin.on('data',chunk=>{{line+=chunk;const pos=line.indexOf('\n');
            if(pos<0)return;const req=JSON.parse(line.slice(0,pos));line=line.slice(pos+1);
            process.stdout.write(JSON.stringify({{jsonrpc:'2.0',id:req.id,result:{{protocolVersion:1}}}})+'\n');}});
            process.stdin.on('end',()=>{{{on_end}}});"#
        );
        let mut command = Command::new("node");
        command
            .args(["-e", &script])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(0x08000000);
        let mut child = command.spawn().expect("Node fixture executable");
        let stdout = child.stdout.take().unwrap();
        let stdin = child.stdin.take().unwrap();
        let (reader, writer): (AgentReader, AgentWriter) = (Box::new(stdout), Box::new(stdin));
        let session = AcpSession::initialize(AcpWire::new(reader, writer), "test")
            .await
            .unwrap();
        AcpProcess {
            session,
            owner: Owner::Adapter(Box::new(child)),
        }
    }

    #[tokio::test]
    #[ignore = "requires installed Node for local child-process fixture"]
    async fn management_shutdown_eof_drains_output_and_reports_exit() {
        let process =
            shutdown_fixture("process.stdout.write('x'.repeat(1024*1024));process.exitCode=0;")
                .await;
        assert_eq!(
            process
                .shutdown_gracefully(Duration::from_secs(5))
                .await
                .unwrap(),
            ShutdownOutcome::Graceful
        );
        let process = shutdown_fixture("process.exitCode=7;").await;
        assert_eq!(
            process
                .shutdown_gracefully(Duration::from_secs(5))
                .await
                .unwrap(),
            ShutdownOutcome::ExitedWithError
        );
        let process = shutdown_fixture("setInterval(()=>{},1000);").await;
        assert_eq!(
            process
                .shutdown_gracefully(Duration::from_millis(100))
                .await
                .unwrap(),
            ShutdownOutcome::Forced
        );
    }

    #[tokio::test]
    async fn receive_preserves_partial_frame_across_cancelled_poll() {
        let (client, mut agent) = duplex(65536);
        let (read, write) = split(client);
        let mut wire = AcpWire::new(read, write);
        agent
            .write_all(br#"{"jsonrpc":"2.0","id":1,"#)
            .await
            .unwrap();
        assert!(timeout(Duration::from_millis(10), wire.receive())
            .await
            .is_err());
        agent.write_all(b"\"result\":{}}\n").await.unwrap();
        assert!(matches!(
            wire.receive().await.unwrap(),
            Incoming::Response { .. }
        ));
    }

    #[tokio::test]
    async fn oversized_frame_fails_without_waiting_for_newline() {
        let (client, mut agent) = duplex(65536);
        let (read, write) = split(client);
        let mut wire = AcpWire::new(read, write);
        let writer = tokio::spawn(async move {
            let _ = agent.write_all(&vec![b'x'; acp::MAX_FRAME_BYTES + 1]).await;
        });
        assert!(matches!(
            wire.receive().await,
            Err(AcpError::Protocol(acp::ProtocolError::FrameTooLarge))
        ));
        writer.await.unwrap();
        assert!(matches!(wire.receive().await, Err(AcpError::Failed)));
    }
}
