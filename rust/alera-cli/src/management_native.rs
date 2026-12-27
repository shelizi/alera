//! Claude Code and Codex without an adapter. The Host starts the program the
//! person installed and signed in to, speaks its own protocol, and hands the
//! conversation on in the ACP vocabulary every other Agent already uses, so
//! chats, dispatching and approvals do not know which connection they have.
//!
//! The program does its own sign-in and its own requests. Alera neither reads
//! its credentials nor calls a model by itself.
use alera_core::management_acp::{ManagementConnection, ManagementProvider};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Mutex,
    time::{Duration, Instant, SystemTime},
};

mod bridge;
mod choices;
mod claude;
mod claude_tools;
mod codex;
mod codex_approvals;
mod codex_items;
mod ledger;
mod plain;
#[cfg(test)]
mod tests;

pub(crate) use bridge::{connect, reconnect, Bridge, Connect, Kept};
pub(crate) use ledger::{Ledger, Progress};

const VERSION_TIMEOUT: Duration = Duration::from_secs(10);
/// Where a tested connection reports its kind of sign-in.
pub(crate) const SIGN_IN: &str = "alera/signIn";
/// Tells a program, before it starts, that suggestions are shown.
pub(crate) const SUGGEST: &str = "alera/suggest";
/// The stop reason of a message that became part of the turn before it.
pub(crate) const JOINED: &str = "alera/joined";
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
    let native = || {
        installed_program(provider).map(|executable| Launch {
            connection: ManagementConnection::Native,
            executable,
        })
    };
    match kept {
        Some(ManagementConnection::Native) => return native(),
        None if adapter.is_none() => {
            if let Some(launch) = native() {
                return Some(launch);
            }
        }
        _ => {}
    }
    crate::management_agent::resolve_preset(provider, adapter)
        .ok()
        .map(|executable| Launch {
            connection: ManagementConnection::Acp,
            executable,
        })
}

fn installed_program(provider: ManagementProvider) -> Option<PathBuf> {
    let program = provider.native_program()?;
    let file =
        crate::management_agent::find_installed_program(program.executable, &search_path()?)?;
    (version_of(&file)? >= program.minimum).then_some(file)
}

/// A Host started from the desktop does not have the PATH of the person's shell.
fn search_path() -> Option<std::ffi::OsString> {
    #[cfg(not(windows))]
    if let Ok(runtime) = tokio::runtime::Handle::try_current() {
        let inherited = std::env::var("PATH").ok();
        let merged = runtime.block_on(crate::login_shell_environment::login_shell_merged_path(
            inherited.as_deref(),
        ));
        if let Some(path) = merged {
            return Some(path.into());
        }
    }
    std::env::var_os("PATH")
}

/// The version of a program, asked once for each installed file.
/// Only a good answer is kept: an updated program behind an unchanged shim is
/// then found the next time.
fn version_of(file: &Path) -> Option<[u64; 3]> {
    type Known = BTreeMap<PathBuf, (u64, SystemTime, [u64; 3])>;
    static KNOWN: Mutex<Known> = Mutex::new(BTreeMap::new());
    let meta = file.metadata().ok()?;
    let (size, changed) = (meta.len(), meta.modified().ok()?);
    let mut known = KNOWN.lock().unwrap_or_else(|p| p.into_inner());
    if let Some((_, _, version)) = known
        .get(file)
        .filter(|(s, c, _)| (*s, *c) == (size, changed))
    {
        return Some(*version);
    }
    let version = ask_version(file)?;
    known.insert(file.to_owned(), (size, changed, version));
    Some(version)
}

fn ask_version(file: &Path) -> Option<[u64; 3]> {
    use std::io::Read;
    let mut child = alera_core::child_process::windowless_command(file)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + VERSION_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let mut text = Vec::new();
    child
        .stdout
        .take()?
        .take(4096)
        .read_to_end(&mut text)
        .ok()?;
    parse_version(&String::from_utf8_lossy(&text))
}

fn parse_version(text: &str) -> Option<[u64; 3]> {
    text.split_whitespace().find_map(|word| {
        let mut parts = word.split('.');
        let version = [
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
            parts.next()?.split(['-', '+']).next()?.parse().ok()?,
        ];
        Some(version)
    })
}
