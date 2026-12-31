//! Claude Code and Codex without an adapter. The Host starts the program the
//! person installed and signed in to, speaks its own protocol, and hands the
//! conversation on in the ACP vocabulary every other Agent already uses, so
//! chats, dispatching and approvals do not know which connection they have.
//!
//! The program does its own sign-in and its own requests. Alera neither reads
//! its credentials nor calls a model by itself.
use alera_core::management_acp::{ManagementConnection, ManagementProvider, NativeProgram};
use serde_json::{json, Value};
use std::path::PathBuf;

mod bridge;
mod choices;
mod claude;
mod claude_tools;
mod codex;
mod codex_approvals;
mod codex_items;
mod installed;
mod ledger;
mod plain;
#[cfg(test)]
mod tests;

pub(crate) use bridge::{connect, reconnect, Bridge, Connect, Kept};
pub(crate) use installed::{NativeProblem, Patience};
pub(crate) use installed::parse_version;
use installed::{version_of, Told};
pub(crate) use ledger::{Ledger, Progress};

/// Where a tested connection reports its kind of sign-in.
pub(crate) const SIGN_IN: &str = "alera/signIn";
/// Tells a program, before it starts, that suggestions are shown.
pub(crate) const SUGGEST: &str = "alera/suggest";
/// Exchanges the servers with the tools of an open conversation. The answer
/// says which ones run then: `TOOLS_NEW`, `TOOLS_FORMER` or neither.
pub(crate) const RENEW_TOOLS: &str = "alera/renewTools";
pub(crate) const TOOLS_NEW: &str = "new";
pub(crate) const TOOLS_FORMER: &str = "former";
/// The stop reason of a message that became part of the turn before it.
pub(crate) const JOINED: &str = "alera/joined";
/// Tells with `state` that a turn nobody asked for `began` or `ended`, for
/// example because a subagent came back. Its end has a `stopReason` or an
/// `error`. An end without a beginning says it about the words so far.
pub(crate) const OWN_TURN: &str = "alera/own_turn";
/// Takes back a message that waits. A translator that cannot ignores it.
pub(crate) const WITHDRAW: &str = "alera/withdraw";
const MAX_TEXT: usize = 64 * 1024;
/// Requests of a Host that ended may still be answered. The next Host leaves
/// this many numbers out, so it never takes such an answer for its own.
pub(crate) const STRAY_REQUESTS: u64 = 1000;

/// What a translator wants to happen after one message.
#[derive(Default)]
struct Outbox {
    to_client: Vec<Value>,
    to_agent: Vec<Value>,
    launch: Option<Vec<String>>,
}

impl Outbox {
    fn reply(&mut self, id: &Value, result: Value) {
        self.to_client
            .push(json!({"jsonrpc":"2.0","id":id,"result":result}));
    }

    fn refuse(&mut self, id: &Value, code: i64, message: &str) {
        self.to_client
            .push(json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}}));
    }

    fn update(&mut self, session: &str, update: Value) {
        self.to_client
            .push(json!({"jsonrpc":"2.0","method":"session/update",
            "params":{"sessionId":session,"update":update}}));
    }

    fn text(&mut self, session: &str, kind: &str, text: &str) {
        if !text.is_empty() {
            self.update(
                session,
                json!({"sessionUpdate":kind,"content":{"type":"text","text":text}}),
            );
        }
    }
}

/// Turns the messages of one side into those of the other. It performs no
/// input or output, so every rule can be tested with plain values.
///
/// A second `session/prompt` while one is running is given to the program at
/// once, which decides when to read it. Its answer is `JOINED` when the program
/// read it within the running turn. Otherwise it is the next turn.
trait Translator: Send {
    fn client(&mut self, message: Value, out: &mut Outbox);
    fn agent(&mut self, message: Value, out: &mut Outbox);
    /// Only a connection test: the answer to `initialize` must come from the
    /// program itself and say how it is signed in. No conversation follows.
    fn probe(&mut self);
    /// The program ended. Requests still open must be refused.
    fn ended(&mut self, out: &mut Outbox);
    /// Everything it knows, for the Host that takes over.
    fn save(&self) -> Value;
    fn restored(&mut self) {}
}

/// In the request that opens a conversation: it may only read, and this is
/// where besides its own folder. Nothing later takes the limit away.
pub(crate) const READ_ONLY: &str = "alera/readOnly";

/// The folders of a request that opens a conversation which may only read.
fn read_only_folders(params: &Value) -> Option<Vec<String>> {
    let folders = params["_meta"][READ_ONLY].as_array()?;
    Some(folders.iter().filter_map(|f| f.as_str().map(str::to_owned)).collect())
}

fn translator(provider: ManagementProvider, version: &str) -> Option<Box<dyn Translator>> {
    match provider {
        ManagementProvider::Claude => Some(Box::new(claude::Claude::default())),
        ManagementProvider::Codex => Some(Box::new(codex::Codex::new(version))),
        _ => None,
    }
}

fn restore(
    provider: ManagementProvider,
    connection: ManagementConnection,
    saved: Value,
) -> Option<Box<dyn Translator>> {
    let mut translator: Box<dyn Translator> = match (connection, provider) {
        (ManagementConnection::Acp, _) => Box::new(plain::Plain::new(provider)),
        (_, ManagementProvider::Claude) => {
            Box::new(serde_json::from_value::<claude::Claude>(saved).ok()?)
        }
        (_, ManagementProvider::Codex) => {
            Box::new(serde_json::from_value::<codex::Codex>(saved).ok()?)
        }
        _ => return None,
    };
    translator.restored();
    Some(translator)
}

/// `sign_in` tells who bills the work: "subscription", "usage" or "provider".
/// In the answer that opens a conversation: the program has no account.
pub(crate) const SIGNED_OUT: &str = "alera.dev/signedOut";

fn initialized(sign_in: Option<&str>) -> Value {
    json!({"protocolVersion":alera_core::management_acp::ACP_VERSION,
        "_meta":{SIGN_IN:sign_in},
        "agentCapabilities":{"loadSession":true,"promptCapabilities":{"image":true}}})
}

/// Keeps both ends, because commands report what matters last.
fn bounded(text: &str) -> String {
    if text.len() <= MAX_TEXT {
        return text.to_owned();
    }
    let floor = |mut at: usize| {
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        at
    };
    format!(
        "{}\n…\n{}",
        &text[..floor(MAX_TEXT / 4)],
        &text[floor(text.len() - MAX_TEXT * 3 / 4)..]
    )
}

/// One readable line for a tool call.
fn line(text: &str) -> String {
    let mut line: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() > 200 {
        line = line.chars().take(199).collect();
        line.push('…');
    }
    line
}

fn text_content(text: &str) -> Value {
    json!([{"type":"content","content":{"type":"text","text":bounded(text)}}])
}

fn select(id: &str, name: &str, category: &str, current: &str, options: Vec<Value>) -> Value {
    json!({"id":id,"name":name,"category":category,"type":"select",
        "currentValue":current,"options":options})
}

/// Text, pictures and links of one message.
enum Part {
    Text(String),
    Picture { mime: String, data: String },
}

fn parts(prompt: &Value) -> Vec<Part> {
    prompt
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|block| match block["type"].as_str()? {
            "text" => Some(Part::Text(block["text"].as_str()?.to_owned())),
            "image" => Some(Part::Picture {
                mime: block["mimeType"].as_str()?.to_owned(),
                data: block["data"].as_str()?.to_owned(),
            }),
            "resource_link" => {
                let uri = block["uri"].as_str()?;
                let path = url::Url::parse(uri)
                    .ok()
                    .and_then(|url| url.to_file_path().ok())
                    .map_or_else(|| uri.to_owned(), |path| path.display().to_string());
                Some(Part::Text(format!("Attached file: {path}")))
            }
            _ => None,
        })
        .collect()
}

/// How one conversation of a provider is started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Launch {
    pub(crate) connection: ManagementConnection,
    pub(crate) executable: PathBuf,
}

/// `kept` is the connection an earlier conversation began with; a new one uses
/// the vendor program when it is recent enough and no adapter was chosen.
/// Searches PATH and may ask a program for its version, so never call this on
/// the server actor.
pub(crate) fn resolve_launch(
    provider: ManagementProvider,
    adapter: Option<PathBuf>,
    kept: Option<ManagementConnection>,
) -> Option<Launch> {
    find_launch(provider, adapter, kept, Patience::Look).launch
}

/// How an Agent can be started, and why not by the vendor program itself.
pub(crate) struct Found {
    pub launch: Option<Launch>,
    pub problem: Option<NativeProblem>,
}

pub(crate) fn find_launch(
    provider: ManagementProvider,
    adapter: Option<PathBuf>,
    kept: Option<ManagementConnection>,
    patience: Patience,
) -> Found {
    let wanted = match kept {
        Some(kept) => kept == ManagementConnection::Native,
        None => adapter.is_none(),
    };
    let path = search_path();
    let mut problem = None;
    if let Some(program) = provider.native_program().filter(|_| wanted) {
        match installed_program(program, patience, &path) {
            Ok(executable) => {
                let connection = ManagementConnection::Native;
                return Found {
                    launch: Some(Launch {
                        connection,
                        executable,
                    }),
                    problem,
                };
            }
            Err(why) => problem = Some(why),
        }
    }
    let launch = may_use_adapter(kept, problem, patience)
        .then(|| crate::management_agent::resolve_preset(provider, adapter, &path).ok())
        .flatten()
        .map(|executable| Launch {
            connection: ManagementConnection::Acp,
            executable,
        });
    Found { launch, problem }
}

/// A conversation never changes its connection. So a program that is only slow
/// right now must not make a new one use the adapter for good.
fn may_use_adapter(
    kept: Option<ManagementConnection>,
    problem: Option<NativeProblem>,
    patience: Patience,
) -> bool {
    let slow = patience == Patience::Start && matches!(problem, Some(NativeProblem::Unanswered(_)));
    kept != Some(ManagementConnection::Native) && !slow
}

fn installed_program(
    program: NativeProgram,
    patience: Patience,
    path: &std::ffi::OsStr,
) -> Result<PathBuf, NativeProblem> {
    let files = crate::management_agent::installed_programs(program.executable, path);
    choose_program(program, files, |file| {
        version_of(file, program.minimum, patience, path)
    })
}

/// The first one that is recent enough: an old copy from another installer
/// must not hide it. Otherwise what is closest to a program that works.
fn choose_program(
    program: NativeProgram,
    files: Vec<PathBuf>,
    version: impl Fn(&std::path::Path) -> Told,
) -> Result<PathBuf, NativeProblem> {
    let mut problem = NativeProblem::Missing(program);
    for file in files {
        let found = match version(&file) {
            Told::Version(found) if found >= program.minimum => return Ok(file),
            Told::Version(found) => NativeProblem::Outdated(program, found),
            Told::Nothing => NativeProblem::Unanswered(program),
            Told::Nonsense => NativeProblem::Broken(program),
        };
        if found.hope() > problem.hope() {
            problem = found;
        }
    }
    Err(problem)
}

/// The program for a conversation that may only read, when it is at least as
/// new as the one whose limits were checked. Never call this on the server actor.
pub(crate) fn read_only_program(provider: ManagementProvider) -> Option<PathBuf> {
    let minimum = match provider {
        ManagementProvider::Claude => [2, 1, 358],
        ManagementProvider::Codex => [0, 178, 0],
        _ => return None,
    };
    let program = NativeProgram {
        minimum,
        ..provider.native_program()?
    };
    installed_program(program, Patience::Start, &search_path()).ok()
}

/// Every folder in which an Agent may be. Waits for the login shell, so never
/// call this on the server actor.
pub(crate) fn search_path() -> std::ffi::OsString {
    #[cfg(not(windows))]
    if let Ok(runtime) = tokio::runtime::Handle::try_current() {
        return runtime.block_on(crate::login_shell_environment::program_search_path());
    }
    #[cfg(windows)]
    return crate::login_shell_environment::windows_program_search_path();
    #[cfg(not(windows))]
    std::env::var_os("PATH").unwrap_or_default()
}
