//! Reusable, local stdio LSP session for Native editor navigation.
//!
//! Launch is deliberately explicit: the caller must supply a reviewed
//! absolute executable and arguments. Never resolve commands from repository
//! data, start servers on render, or interpret shell command strings.
//! The UI runs this service on its background executor, not the GPUI thread.
use crate::child_process::windowless_command;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashSet},
    ffi::OsString,
    fs::File,
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc::{self, Receiver, SyncSender, TrySendError},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};
use url::Url;

const MAX_FRAME: usize = 4 * 1024 * 1024;
const MAX_HEADER: usize = 8192;
pub const MAX_DOCUMENT: usize = 256 * 1024;
pub const MAX_OPEN_DOCUMENTS: usize = 49;
pub const MAX_OPEN_DOCUMENT_BYTES: usize = 4 * 1024 * 1024;

/// An exact, committed editor buffer, never a provisional IME value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavigationBuffer {
    pub instance: u64,
    pub path: PathBuf,
    pub text: String,
}
const MAX_LOCATIONS: usize = 1000;
const MAX_LOCATION_CANDIDATES: usize = 4096;
const POLL: Duration = Duration::from_millis(25);

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NavigationKind {
    Definition,
    Implementation,
    References,
}

impl NavigationKind {
    fn method(self) -> &'static str {
        match self {
            Self::Definition => "textDocument/definition",
            Self::Implementation => "textDocument/implementation",
            Self::References => "textDocument/references",
        }
    }

    fn capability(self) -> &'static str {
        match self {
            Self::Definition => "definitionProvider",
            Self::Implementation => "implementationProvider",
            Self::References => "referencesProvider",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub line: usize,
    pub character: usize,
}

impl Position {
    fn json(self) -> Value {
        json!({"line": self.line, "character": self.character})
    }
    fn parse(value: &Value) -> Option<Self> {
        Some(Self {
            line: usize::try_from(value["line"].as_u64()?).ok()?,
            character: usize::try_from(value["character"].as_u64()?).ok()?,
        })
    }
}

// LSP line breaks are LF, CRLF or CR. Reject positions inside a CRLF pair
// or a UTF-16 surrogate instead of guessing the destination.
pub(super) fn line_spans(text: &str) -> impl Iterator<Item = (usize, usize)> + '_ {
    let bytes = text.as_bytes();
    let mut start = 0;
    let mut done = false;
    std::iter::from_fn(move || {
        if done {
            return None;
        }
        let end = start
            + bytes[start..]
                .iter()
                .position(|&b| b == b'\r' || b == b'\n')
                .unwrap_or(bytes.len() - start);
        let line = (start, end);
        if end == bytes.len() {
            done = true;
        } else {
            start = end
                + if bytes[end] == b'\r' && bytes.get(end + 1) == Some(&b'\n') {
                    2
                } else {
                    1
                };
        }
        Some(line)
    })
}

pub fn utf16_position(text: &str, byte_offset: usize) -> Option<Position> {
    if !text.is_char_boundary(byte_offset) {
        return None;
    }
    for (line, (start, end)) in line_spans(text).enumerate() {
        if (start..=end).contains(&byte_offset) {
            return Some(Position {
                line,
                character: text[start..byte_offset].encode_utf16().count(),
            });
        }
    }
    None
}

fn utf16_byte_offset(text: &str, position: Position) -> Option<usize> {
    let (start, end) = line_spans(text).nth(position.line)?;
    let mut units = 0;
    for (offset, ch) in text[start..end].char_indices() {
        if units == position.character {
            return Some(start + offset);
        }
        units += ch.len_utf16();
        if units > position.character {
            return None;
        }
    }
    (units == position.character).then_some(end)
}

/// Encode a single minimal contiguous edit instead of resending the whole
/// document to an incremental-sync server. Shared prefix and suffix must
/// remain valid UTF-8 and LSP line boundaries in both snapshots.
fn incremental_change(old: &str, new: &str) -> io::Result<Value> {
    fn boundary(text: &str, at: usize) -> bool {
        text.is_char_boundary(at)
            && !(at > 0
                && text.as_bytes().get(at - 1) == Some(&b'\r')
                && text.as_bytes().get(at) == Some(&b'\n'))
    }
    let mut prefix = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    while !boundary(old, prefix) || !boundary(new, prefix) {
        prefix -= 1;
    }
    let remaining = (old.len() - prefix).min(new.len() - prefix);
    let mut suffix = old
        .bytes()
        .rev()
        .zip(new.bytes().rev())
        .take(remaining)
        .take_while(|(a, b)| a == b)
        .count();
    while !boundary(old, old.len() - suffix) || !boundary(new, new.len() - suffix) {
        suffix -= 1;
    }
    let start =
        utf16_position(old, prefix).ok_or_else(|| invalid("Invalid incremental edit start"))?;
    let end = utf16_position(old, old.len() - suffix)
        .ok_or_else(|| invalid("Invalid incremental edit end"))?;
    Ok(
        json!({"range":{"start":start.json(),"end":end.json()},"text":&new[prefix..new.len()-suffix]}),
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavigationLocation {
    pub path: PathBuf,
    /// One-based line and Unicode scalar column used by Native Editor.
    pub line: usize,
    pub column: usize,
    /// Hash of the exact UTF-8 snapshot used for coordinate conversion.
    pub text_hash: u64,
}

pub fn navigation_text_hash(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NavigationResult {
    pub locations: Vec<NavigationLocation>,
    pub rejected: usize,
    pub truncated: bool,
}

fn local_path(root: &Path, path: &Path) -> io::Result<PathBuf> {
    let path = dunce::canonicalize(path)?;
    if !path.starts_with(root) || !path.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Language server location is outside the local workspace",
        ));
    }
    Ok(path)
}

fn file_uri(path: &Path) -> io::Result<String> {
    Url::from_file_path(path)
        .map(|uri| uri.to_string())
        .map_err(|_| invalid("Invalid local file URI"))
}

fn uri_path(uri: &str) -> Option<PathBuf> {
    let uri = Url::parse(uri).ok()?;
    if uri.scheme() != "file" || uri.query().is_some() || uri.fragment().is_some() {
        return None;
    }
    // Reject network/UNC destinations before touching the filesystem.
    if uri
        .host_str()
        .is_some_and(|host| !host.is_empty() && host != "localhost")
    {
        return None;
    }
    uri.to_file_path().ok()
}

fn checked_document(text: &str) -> io::Result<()> {
    if text.len() > MAX_DOCUMENT || text.contains('\0') {
        return Err(invalid(
            "Language server document exceeds Native editor limits",
        ));
    }
    Ok(())
}

fn read_target(path: &Path) -> io::Result<String> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_DOCUMENT as u64 + 1)
        .read_to_end(&mut bytes)?;
    let text = String::from_utf8(bytes).map_err(|_| invalid("Non-UTF8 language server target"))?;
    checked_document(&text)?;
    Ok(text)
}

// Windows servers commonly normalize drive letters and path casing in
// file URIs (rust-analyzer does this). Permit ASCII casing differences in
// the lexical precheck, but keep the strict canonical root check below.
// Never allow a different drive, network path or parent traversal.
fn lexical_workspace_path(root: &Path, path: &Path) -> bool {
    if !path.is_absolute()
        || path
            .components()
            .any(|part| matches!(part, std::path::Component::ParentDir))
    {
        return false;
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        if !matches!(path.components().next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)))
        {
            return false;
        }
        let mut parts = path.components();
        root.components().all(|part| {
            parts.next().is_some_and(|candidate| {
                part == candidate
                    || part
                        .as_os_str()
                        .to_str()
                        .zip(candidate.as_os_str().to_str())
                        .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
            })
        })
    }
    #[cfg(not(windows))]
    {
        path.starts_with(root)
    }
}

fn parse_locations(
    root: &Path,
    documents: &BTreeMap<PathBuf, Document>,
    value: &Value,
) -> io::Result<NavigationResult> {
    let entries: &[Value] = match value {
        Value::Null => &[],
        Value::Array(entries) => entries,
        Value::Object(_) => std::slice::from_ref(value),
        _ => return Err(invalid("Invalid language server navigation response")),
    };
    let mut result = NavigationResult::default();
    let mut seen = HashSet::new();
    // Cache bounded target content per file while resolving repeated hits.
    // Never retain every full target file in memory.
    let mut cached_target: Option<(PathBuf, String)> = None;
    let mut total_read = 0usize;
    for entry in entries.iter().take(MAX_LOCATION_CANDIDATES) {
        if result.locations.len() >= MAX_LOCATIONS || total_read > 16 * 1024 * 1024 {
            result.truncated = true;
            break;
        }
        let location = (|| {
            let (uri, range) = if let Some(uri) = entry["targetUri"].as_str() {
                (uri, &entry["targetSelectionRange"])
            } else {
                (entry["uri"].as_str()?, &entry["range"])
            };
            let position = Position::parse(&range["start"])?;
            let end_position = Position::parse(&range["end"])?;
            // Check the lexical root before canonicalizing, then check the
            // resolved root too (symlink and junction escape protection).
            let candidate = uri_path(uri)?;
            if !lexical_workspace_path(root, &candidate) {
                return None;
            }
            let path = local_path(root, &candidate).ok()?;
            let text = if let Some(document) = documents.get(&path) {
                document.text.as_str()
            } else {
                if cached_target
                    .as_ref()
                    .is_none_or(|(cached, _)| cached != &path)
                {
                    let text = read_target(&path).ok()?;
                    total_read = total_read.saturating_add(text.len());
                    cached_target = Some((path.clone(), text));
                }
                cached_target.as_ref()?.1.as_str()
            };
            let offset = utf16_byte_offset(text, position)?;
            let end_offset = utf16_byte_offset(text, end_position)?;
            if end_offset < offset {
                return None;
            }
            let (line_start, _) = line_spans(text).nth(position.line)?;
            Some(NavigationLocation {
                path,
                line: position.line.checked_add(1)?,
                column: text[line_start..offset].chars().count().checked_add(1)?,
                text_hash: navigation_text_hash(text),
            })
        })();
        match location {
            Some(location) => {
                if seen.insert((location.path.clone(), location.line, location.column)) {
                    result.locations.push(location);
                }
            }
            None => result.rejected += 1,
        }
    }
    result.truncated |= entries.len() > MAX_LOCATION_CANDIDATES;
    Ok(result)
}

fn read_frame(reader: &mut impl BufRead) -> io::Result<Value> {
    let mut total = 0;
    let mut length = None;
    loop {
        let mut line = Vec::new();
        let remaining = MAX_HEADER.saturating_sub(total);
        let count = (&mut *reader)
            .take(remaining as u64 + 1)
            .read_until(b'\n', &mut line)?;
        if count == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Language server closed stdout",
            ));
        }
        total += count;
        if total > MAX_HEADER || !line.ends_with(b"\r\n") {
            return Err(invalid("Invalid language server header"));
        }
        if line == b"\r\n" {
            break;
        }
        let line = std::str::from_utf8(&line[..line.len() - 2])
            .map_err(|_| invalid("Invalid language server header"))?;
        let (name, value) = line
            .split_once(':')
            .ok_or_else(|| invalid("Invalid language server header"))?;
        if name.eq_ignore_ascii_case("Content-Length") {
            if length.is_some() {
                return Err(invalid("Duplicate Content-Length"));
            }
            length = Some(
                value
                    .trim()
                    .parse::<usize>()
                    .map_err(|_| invalid("Invalid Content-Length"))?,
            );
        }
    }
    let length = length
        .filter(|length| *length > 0 && *length <= MAX_FRAME)
        .ok_or_else(|| invalid("Language server frame exceeds limits"))?;
    let mut bytes = vec![0; length];
    reader.read_exact(&mut bytes)?;
    let message: Value =
        serde_json::from_slice(&bytes).map_err(|_| invalid("Invalid language server JSON"))?;
    if !message.is_object() || message["jsonrpc"] != "2.0" {
        return Err(invalid("Invalid language server JSON-RPC envelope"));
    }
    Ok(message)
}

fn encode_frame(message: &Value) -> io::Result<Vec<u8>> {
    let body = serde_json::to_vec(message)
        .map_err(|_| invalid("Cannot encode language server request"))?;
    if body.len() > MAX_FRAME {
        return Err(invalid("Language server request exceeds frame limit"));
    }
    let mut frame = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    frame.extend_from_slice(&body);
    Ok(frame)
}

type WriteJob = (Vec<u8>, SyncSender<io::Result<()>>);

struct Document {
    path: PathBuf,
    uri: String,
    text: String,
    language_id: String,
    version: i64,
}

/// A reviewed local provider command. No automatic PATH search, shell
/// expansion, installation or portable-config executable approval.
#[derive(Clone, Debug)]
pub struct ReviewedLaunch {
    executable: PathBuf,
    args: Vec<OsString>,
    rust_navigation: bool,
    node_navigation: bool,
}

impl ReviewedLaunch {
    pub fn new(executable: PathBuf, args: Vec<OsString>) -> io::Result<Self> {
        if !executable.is_absolute()
            || !executable.is_file()
            || args.len() > 32
            || args.iter().any(|arg| arg.len() > 4096)
        {
            return Err(invalid(
                "Review an absolute local language server executable",
            ));
        }
        #[cfg(windows)]
        if executable
            .extension()
            .and_then(|ext| ext.to_str())
            .is_none_or(|ext| !ext.eq_ignore_ascii_case("exe"))
        {
            return Err(invalid(
                "Native language server must be an executable, not a shell wrapper",
            ));
        }
        Ok(Self {
            executable,
            args,
            rust_navigation: false,
            node_navigation: false,
        })
    }

    pub(crate) fn node_navigation(mut self) -> Self {
        self.node_navigation = true;
        self
    }

    pub(crate) fn rust_navigation(mut self) -> Self {
        self.rust_navigation = true;
        self
    }
}

/// One background-owned session per reviewed executable/workspace. The
/// session retains the current document and negotiated capabilities so
/// repeat navigation avoids server startup and redundant document sync.
pub struct LspSession {
    child: Option<Child>,
    #[cfg(windows)]
    job: Option<std::os::windows::io::OwnedHandle>,
    write: Option<SyncSender<WriteJob>>,
    read: Receiver<io::Result<Value>>,
    root: PathBuf,
    root_uri: String,
    capabilities: Value,
    rust_navigation: bool,
    rust_status: Arc<AtomicU8>,
    sync_kind: u8,
    documents: BTreeMap<PathBuf, Document>,
    next_id: i64,
}

// rust-analyzer can answer null until the workspace index is available.
// Track only its bounded readiness bit; don't queue diagnostic messages.
const STATUS_UNKNOWN: u8 = 0;
const STATUS_BUSY: u8 = 1;
const STATUS_READY: u8 = 2;

fn rust_navigation_options() -> Value {
    // A navigation-only client does not need to execute project build
    // scripts, proc macros or flycheck. Cargo metadata is still required.
    json!({"cargo":{"buildScripts":{"enable":false}},"procMacro":{"enable":false},"checkOnSave":false})
}

fn update_rust_status(message: &Value, status: &AtomicU8) {
    if message["method"] == "experimental/serverStatus" && message.get("id").is_none() {
        if let Some(quiescent) = message["params"]["quiescent"].as_bool() {
            status.store(
                if quiescent { STATUS_READY } else { STATUS_BUSY },
                Ordering::Release,
            );
        }
    }
}

fn remaining(deadline: Instant, canceled: &AtomicBool) -> io::Result<Duration> {
    if canceled.load(Ordering::Acquire) {
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "Language server request canceled",
        ));
    }
    deadline
        .checked_duration_since(Instant::now())
        .filter(|time| !time.is_zero())
        .map(|time| time.min(POLL))
        .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "Language server request timed out"))
}

fn wait<T>(receiver: &Receiver<T>, deadline: Instant, canceled: &AtomicBool) -> io::Result<T> {
    loop {
        match receiver.recv_timeout(remaining(deadline, canceled)?) {
            Ok(value) => return Ok(value),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "Language server transport closed",
                ))
            }
        }
    }
}

impl LspSession {
    pub(super) fn workspace_root(&self) -> &Path {
        &self.root
    }

    pub fn start(
        root: &Path,
        launch: &ReviewedLaunch,
        timeout: Duration,
        canceled: &AtomicBool,
    ) -> io::Result<Self> {
        let deadline = Instant::now() + timeout;
        remaining(deadline, canceled)?;
        let root = dunce::canonicalize(root)?;
        if !root.is_dir() {
            return Err(invalid("Invalid language server workspace"));
        }
        let root_uri = file_uri(&root)?;
        let mut command = windowless_command(&launch.executable);
        if launch.node_navigation {
            // Do not inherit ambient preload/loader or module search options.
            for key in [
                "NODE_OPTIONS",
                "NODE_PATH",
                "NODE_REPL_EXTERNAL_MODULE",
                "NODE_V8_COVERAGE",
                "NODE_DEBUG",
                "NODE_DEBUG_NATIVE",
            ] {
                command.env_remove(key);
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let stderr = Stdio::null();
        #[cfg(test)]
        let stderr = if std::env::var_os("ALERA_TEST_LSP_DIAGNOSTICS").is_some() {
            Stdio::inherit()
        } else {
            stderr
        };
        let mut child = command
            .args(&launch.args)
            .current_dir(&root)
            .env_remove("ALERA_WORKSPACE_ID")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(stderr)
            .spawn()?;
        #[cfg(windows)]
        let job = match contain_windows_child(&child) {
            Ok(job) => job,
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        };
        let stdin = child.stdin.take().expect("piped stdin");
        let stdout = child.stdout.take().expect("piped stdout");
        let (read_tx, read) = mpsc::sync_channel(32);
        let rust_status = Arc::new(AtomicU8::new(STATUS_UNKNOWN));
        let read_status = rust_status.clone();
        let track_rust = launch.rust_navigation;
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let result = read_frame(&mut reader);
                let failed = result.is_err();
                if track_rust {
                    if let Ok(message) = &result {
                        update_rust_status(message, &read_status);
                    }
                }
                // Diagnostics, logs and progress are not navigation results.
                if result.as_ref().is_ok_and(|message| {
                    message.get("method").is_some() && message.get("id").is_none()
                }) {
                    continue;
                }
                // Bounded queue; fail closed rather than accumulate a flood
                // or block indefinitely with a dead session receiver.
                if read_tx.try_send(result).is_err() || failed {
                    break;
                }
            }
        });
        let (write, write_rx) = mpsc::sync_channel::<WriteJob>(1);
        thread::spawn(move || {
            let mut stdin = stdin;
            while let Ok((bytes, done)) = write_rx.recv() {
                let result = stdin.write_all(&bytes).and_then(|_| stdin.flush());
                let failed = result.is_err();
                let _ = done.send(result);
                if failed {
                    break;
                }
            }
        });
        let mut session = Self {
            child: Some(child),
            #[cfg(windows)]
            job: Some(job),
            write: Some(write),
            read,
            root,
            root_uri: root_uri.clone(),
            capabilities: Value::Null,
            rust_navigation: launch.rust_navigation,
            rust_status,
            sync_kind: 0,
            documents: BTreeMap::new(),
            next_id: 1,
        };
        let mut initialize = json!({
            "processId": std::process::id(),
            "rootUri": root_uri,
            "workspaceFolders": [{"uri": session.root_uri, "name": "Workspace"}],
            "capabilities": {
                "general": {"positionEncodings": ["utf-16"]},
                "workspace": {"workspaceFolders": true, "configuration": true, "applyEdit": false},
                "textDocument": {
                    "synchronization": {"dynamicRegistration": false, "didSave": false},
                    "definition": {"linkSupport": true},
                    "implementation": {"linkSupport": true},
                    "references": {"dynamicRegistration": false}
                }
            },
            "clientInfo": {"name": "Alera Native"}
        });
        if launch.rust_navigation {
            initialize["capabilities"]["experimental"] = json!({"serverStatusNotification":true});
            initialize["initializationOptions"] = rust_navigation_options();
        }
        let initialized = session.request("initialize", initialize, deadline, canceled)?;
        session.capabilities = initialized
            .get("capabilities")
            .cloned()
            .filter(Value::is_object)
            .ok_or_else(|| invalid("Missing language server capabilities"))?;
        if session.capabilities["positionEncoding"]
            .as_str()
            .is_some_and(|encoding| encoding != "utf-16")
        {
            return Err(invalid(
                "Language server did not negotiate UTF-16 positions",
            ));
        }
        let sync = &session.capabilities["textDocumentSync"];
        session.sync_kind = if sync.is_number() {
            sync.as_u64()
                .and_then(|kind| u8::try_from(kind).ok())
                .unwrap_or(0)
        } else if sync["openClose"] == true {
            sync["change"]
                .as_u64()
                .and_then(|kind| u8::try_from(kind).ok())
                .unwrap_or(0)
        } else {
            0
        };
        if !matches!(session.sync_kind, 1 | 2) {
            return Err(invalid(
                "Language server does not support document synchronization",
            ));
        }
        session.notify("initialized", json!({}), deadline, canceled)?;
        Ok(session)
    }

    pub fn supports(&self, kind: NavigationKind) -> bool {
        let capability = &self.capabilities[kind.capability()];
        capability == true || capability.is_object()
    }

    fn send(&self, message: Value, deadline: Instant, canceled: &AtomicBool) -> io::Result<()> {
        let bytes = encode_frame(&message)?;
        remaining(deadline, canceled)?;
        let sender = self
            .write
            .as_ref()
            .ok_or_else(|| invalid("Language server session is closed"))?;
        let (done, receiver) = mpsc::sync_channel(1);
        match sender.try_send((bytes, done)) {
            Ok(()) => wait(&receiver, deadline, canceled)?,
            Err(TrySendError::Full(_)) => Err(invalid("Language server write queue is busy")),
            Err(TrySendError::Disconnected(_)) => Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "Language server stdin closed",
            )),
        }
    }

    fn notify(
        &self,
        method: &str,
        params: Value,
        deadline: Instant,
        canceled: &AtomicBool,
    ) -> io::Result<()> {
        self.send(
            json!({"jsonrpc":"2.0","method":method,"params":params}),
            deadline,
            canceled,
        )
    }

    fn reply_to_server(
        &self,
        message: &Value,
        deadline: Instant,
        canceled: &AtomicBool,
    ) -> io::Result<()> {
        let Some(id) = message.get("id") else {
            return Ok(()); // Notification only.
        };
        let result = match message["method"].as_str().unwrap_or("") {
            "workspace/configuration" => {
                let count = message["params"]["items"].as_array().map_or(0, Vec::len);
                if count > 256 {
                    return Err(invalid("Oversized language server configuration request"));
                }
                if self.rust_navigation {
                    let options = rust_navigation_options();
                    let items = message["params"]["items"].as_array();
                    Some(Value::Array(
                        items
                            .into_iter()
                            .flatten()
                            .map(|item| match item["section"].as_str() {
                                None | Some("rust-analyzer") => options.clone(),
                                Some(section) => section
                                    .strip_prefix("rust-analyzer.")
                                    .and_then(|key| {
                                        key.split('.')
                                            .try_fold(&options, |value, key| value.get(key))
                                    })
                                    .cloned()
                                    .unwrap_or(Value::Null),
                            })
                            .collect(),
                    ))
                } else {
                    Some(json!(vec![Value::Null; count]))
                }
            }
            "workspace/workspaceFolders" => Some(json!([{"uri":self.root_uri,"name":"Workspace"}])),
            "window/workDoneProgress/create" => Some(Value::Null),
            "workspace/applyEdit" => {
                Some(json!({"applied":false,"failureReason":"Navigation is read-only"}))
            }
            _ => None,
        };
        let reply = match result {
            Some(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
            None => {
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Unsupported read-only client request"}})
            }
        };
        self.send(reply, deadline, canceled)
    }

    fn request(
        &mut self,
        method: &str,
        params: Value,
        deadline: Instant,
        canceled: &AtomicBool,
    ) -> io::Result<Value> {
        let id = self.next_id;
        self.next_id = self
            .next_id
            .checked_add(1)
            .ok_or_else(|| invalid("Language server request IDs exhausted"))?;
        self.send(
            json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}),
            deadline,
            canceled,
        )?;
        loop {
            let message = wait(&self.read, deadline, canceled)??;
            if message.get("method").is_some() {
                self.reply_to_server(&message, deadline, canceled)?;
                continue;
            }
            if message["id"] != id {
                continue;
            }
            if message.get("error").is_some() {
                // Never surface server-controlled messages containing paths,
                // source text or untrusted terminal control sequences.
                return Err(io::Error::other(
                    "Language server rejected navigation request",
                ));
            }
            return message
                .get("result")
                .cloned()
                .ok_or_else(|| invalid("Missing language server result"));
        }
    }

    fn sync_document(
        &mut self,
        path: &Path,
        language_id: &str,
        text: &str,
        deadline: Instant,
        canceled: &AtomicBool,
    ) -> io::Result<()> {
        checked_document(text)?;
        if language_id.is_empty()
            || language_id.len() > 64
            || !language_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(invalid("Invalid LSP language ID"));
        }
        let path = local_path(&self.root, path)?;
        let uri = file_uri(&path)?;
        if let Some(document) = self.documents.get(&path) {
            if document.language_id == language_id {
                if document.text == text {
                    return Ok(());
                }
                let version = document
                    .version
                    .checked_add(1)
                    .ok_or_else(|| invalid("Document version exhausted"))?;
                let change = if self.sync_kind == 2 {
                    incremental_change(&document.text, text)?
                } else {
                    json!({"text":text})
                };
                self.notify(
                    "textDocument/didChange",
                    json!({
                        "textDocument":{"uri":uri,"version":version},"contentChanges":[change]
                    }),
                    deadline,
                    canceled,
                )?;
                let document = self.documents.get_mut(&path).unwrap();
                document.text = text.to_owned();
                document.version = version;
                return Ok(());
            }
            self.notify(
                "textDocument/didClose",
                json!({"textDocument":{"uri":document.uri}}),
                deadline,
                canceled,
            )?;
        }
        self.notify(
            "textDocument/didOpen",
            json!({
                "textDocument":{"uri":uri,"languageId":language_id,"version":1,"text":text}
            }),
            deadline,
            canceled,
        )?;
        self.documents.insert(
            path.clone(),
            Document {
                path,
                uri,
                text: text.to_owned(),
                language_id: language_id.to_owned(),
                version: 1,
            },
        );
        Ok(())
    }

    fn wait_rust_ready(&mut self, deadline: Instant, canceled: &AtomicBool) -> io::Result<()> {
        if !self.rust_navigation {
            return Ok(());
        }
        // Older servers may not send the optional extension. Give them a
        // short grace interval, then use ordinary LSP requests.
        let grace = Instant::now() + Duration::from_secs(1);
        loop {
            if canceled.load(Ordering::Acquire) {
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "Language navigation canceled",
                ));
            }
            let status = self.rust_status.load(Ordering::Acquire);
            if status == STATUS_READY || (status == STATUS_UNKNOWN && Instant::now() >= grace) {
                return Ok(());
            }
            if Instant::now() >= deadline {
                // Keep the warm server for a subsequent user request rather
                // than repeatedly restarting an expensive workspace index.
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "Rust Analyzer is still indexing; retry when ready",
                ));
            }
            self.service_idle()?;
            thread::sleep(Duration::from_millis(50));
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn navigate(
        &mut self,
        kind: NavigationKind,
        path: &Path,
        language_id: &str,
        text: &str,
        caret_byte: usize,
        timeout: Duration,
        canceled: &AtomicBool,
    ) -> io::Result<NavigationResult> {
        self.navigate_with_buffers(
            kind,
            path,
            language_id,
            text,
            caret_byte,
            &[],
            timeout,
            canceled,
        )
    }

    /// Reconcile the active source plus same-provider dirty editor buffers.
    /// Validate the entire set before emitting any protocol changes. Close
    /// removed documents, retain unchanged versions and increment changed
    /// documents independently, then query the active source.
    #[allow(clippy::too_many_arguments)]
    pub fn navigate_with_buffers(
        &mut self,
        kind: NavigationKind,
        path: &Path,
        language_id: &str,
        text: &str,
        caret_byte: usize,
        buffers: &[NavigationBuffer],
        timeout: Duration,
        canceled: &AtomicBool,
    ) -> io::Result<NavigationResult> {
        if !self.supports(kind) {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "Language server does not support this navigation",
            ));
        }
        let result: io::Result<NavigationResult> = (|| {
            let position =
                utf16_position(text, caret_byte).ok_or_else(|| invalid("Invalid editor caret"))?;
            let deadline = Instant::now() + timeout;
            checked_document(text)?;
            let path = local_path(&self.root, path)?;
            let source_language = super::providers::language_for_path(&path)
                .ok_or_else(|| invalid("Unsupported navigation source language"))?;
            let mut wanted = BTreeMap::new();
            wanted.insert(path.clone(), (language_id, text));
            let mut total = text.len();
            if buffers.len() >= MAX_OPEN_DOCUMENTS {
                return Err(invalid(
                    "Too many unsaved language buffers; save or close some documents",
                ));
            }
            for buffer in buffers {
                remaining(deadline, canceled)?;
                checked_document(&buffer.text)?;
                let target = local_path(&self.root, &buffer.path)?;
                let language = super::providers::language_for_path(&target)
                    .filter(|item| item.settings_id == source_language.settings_id)
                    .ok_or_else(|| {
                        invalid("Unsaved buffer does not belong to this language provider")
                    })?;
                let _ = language;
                total = total
                    .checked_add(buffer.text.len())
                    .ok_or_else(|| invalid("Unsaved buffer size overflow"))?;
                if total > MAX_OPEN_DOCUMENT_BYTES {
                    return Err(invalid(
                        "Unsaved language buffers exceed 4 MiB; save some documents",
                    ));
                }
                let id = super::providers::lsp_language_id(&target)
                    .ok_or_else(|| invalid("Unsupported unsaved buffer language"))?;
                if wanted.insert(target, (id, buffer.text.as_str())).is_some() {
                    return Err(invalid("Duplicate unsaved language buffer"));
                }
            }
            let closed = self
                .documents
                .keys()
                .filter(|path| !wanted.contains_key(*path))
                .cloned()
                .collect::<Vec<_>>();
            for closed_path in closed {
                let document = self.documents.get(&closed_path).unwrap();
                self.notify(
                    "textDocument/didClose",
                    json!({"textDocument":{"uri":document.uri}}),
                    deadline,
                    canceled,
                )?;
                self.documents.remove(&closed_path);
            }
            for (target, (id, content)) in wanted {
                self.sync_document(&target, id, content, deadline, canceled)?;
            }
            self.wait_rust_ready(deadline, canceled)?;
            let document = self
                .documents
                .get(&path)
                .ok_or_else(|| invalid("Language server document is not open"))?;
            let mut params =
                json!({"textDocument":{"uri":document.uri},"position":position.json()});
            if kind == NavigationKind::References {
                params["context"] = json!({"includeDeclaration":true});
            }
            let value = self.request(kind.method(), params, deadline, canceled)?;
            remaining(deadline, canceled)?;
            let found = parse_locations(&self.root, &self.documents, &value)?;
            #[cfg(test)]
            if std::env::var_os("ALERA_TEST_LSP_DIAGNOSTICS").is_some() {
                eprintln!(
                    "LSP {kind:?}: accepted={} rejected={}",
                    found.locations.len(),
                    found.rejected
                );
            }
            Ok(found)
        })();
        // Never reuse a potentially desynchronized or canceled transport.
        if result
            .as_ref()
            .is_err_and(|error| error.kind() != io::ErrorKind::WouldBlock)
        {
            self.terminate();
        }
        result
    }

    /// Service server-initiated requests while a retained session is idle.
    /// No UI callbacks or unbounded queue growth between navigation requests.
    pub fn service_idle(&mut self) -> io::Result<()> {
        let canceled = AtomicBool::new(false);
        let deadline = Instant::now() + Duration::from_millis(500);
        for _ in 0..16 {
            match self.read.try_recv() {
                Ok(Ok(message)) if message.get("method").is_some() => {
                    self.reply_to_server(&message, deadline, &canceled)?
                }
                Ok(Ok(_)) => {}
                Ok(Err(error)) => return Err(error),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Err(invalid("Language server disconnected"))
                }
            }
        }
        Ok(())
    }

    pub fn shutdown(mut self, timeout: Duration) -> io::Result<()> {
        let canceled = AtomicBool::new(false);
        let deadline = Instant::now() + timeout;
        let result = (|| {
            for (_, document) in std::mem::take(&mut self.documents) {
                self.notify(
                    "textDocument/didClose",
                    json!({"textDocument":{"uri":document.uri}}),
                    deadline,
                    &canceled,
                )?;
            }
            self.request("shutdown", Value::Null, deadline, &canceled)?;
            self.notify("exit", Value::Null, deadline, &canceled)?;
            self.write.take();
            loop {
                if let Some(child) = self.child.as_mut() {
                    if let Some(status) = child.try_wait()? {
                        #[cfg(unix)]
                        kill_unix_group(child.id());
                        self.child.take();
                        return if status.success() {
                            Ok(())
                        } else {
                            Err(invalid("Language server exited unsuccessfully"))
                        };
                    }
                } else {
                    return Ok(());
                }
                thread::sleep(remaining(deadline, &canceled)?);
            }
        })();
        self.terminate();
        result
    }

    fn terminate(&mut self) {
        self.write.take();
        self.documents.clear();
        #[cfg(windows)]
        self.job.take();
        if let Some(mut child) = self.child.take() {
            #[cfg(unix)]
            kill_unix_group(child.id());
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(unix)]
fn kill_unix_group(pid: u32) {
    if let Ok(pid) = i32::try_from(pid) {
        if pid > 0 {
            // The child is launched in its own process group. Never signal
            // the desktop process group.
            unsafe {
                libc::kill(-pid, libc::SIGKILL);
            }
        }
    }
}

#[cfg(windows)]
fn contain_windows_child(child: &Child) -> io::Result<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    // Assign before any LSP initialize request, and fail closed if Windows
    // refuses the Job Object. Its ownership follows the background session.
    let raw = unsafe { CreateJobObjectW(None, PCWSTR::null()) }
        .map_err(|_| io::Error::other("Could not create language server Job Object"))?;
    let job = unsafe { OwnedHandle::from_raw_handle(raw.0) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    unsafe {
        SetInformationJobObject(
            HANDLE(job.as_raw_handle()),
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    }
    .map_err(|_| io::Error::other("Could not configure language server Job Object"))?;
    unsafe { AssignProcessToJobObject(HANDLE(job.as_raw_handle()), HANDLE(child.as_raw_handle())) }
        .map_err(|_| io::Error::other("Could not contain language server process"))?;
    Ok(job)
}

impl Drop for LspSession {
    fn drop(&mut self) {
        self.terminate();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lsp_position_handles_unicode_crlf_and_rejects_partial_offsets() {
        let text = "中文🦀\r\nabc\rnext\n";
        assert_eq!(
            utf16_position(text, "中文🦀".len()),
            Some(Position {
                line: 0,
                character: 4
            })
        );
        assert_eq!(utf16_position(text, "中文🦀\r".len()), None);
        assert_eq!(
            utf16_position(text, "中文🦀\r\n".len()),
            Some(Position {
                line: 1,
                character: 0
            })
        );
        assert_eq!(
            utf16_byte_offset(
                text,
                Position {
                    line: 0,
                    character: 3
                }
            ),
            None
        );
        assert_eq!(
            utf16_byte_offset(
                text,
                Position {
                    line: 2,
                    character: 2
                }
            ),
            Some("中文🦀\r\nabc\rne".len())
        );
        assert_eq!(
            utf16_position(text, text.len()),
            Some(Position {
                line: 3,
                character: 0
            })
        );
        assert_eq!(
            utf16_byte_offset(
                text,
                Position {
                    line: 4,
                    character: 0
                }
            ),
            None
        );
    }

    #[test]
    fn lsp_rust_status_tracks_only_quiescence_and_uses_navigation_options() {
        let state = AtomicU8::new(STATUS_UNKNOWN);
        update_rust_status(
            &json!({"method":"experimental/serverStatus","params":{"quiescent":false}}),
            &state,
        );
        assert_eq!(state.load(Ordering::Acquire), STATUS_BUSY);
        update_rust_status(
            &json!({"method":"window/logMessage","params":{"quiescent":true}}),
            &state,
        );
        assert_eq!(state.load(Ordering::Acquire), STATUS_BUSY);
        update_rust_status(
            &json!({"method":"experimental/serverStatus","params":{"quiescent":true}}),
            &state,
        );
        assert_eq!(state.load(Ordering::Acquire), STATUS_READY);
        let options = rust_navigation_options();
        assert_eq!(options["cargo"]["buildScripts"]["enable"], false);
        assert_eq!(options["procMacro"]["enable"], false);
        assert_eq!(options["checkOnSave"], false);
    }

    #[test]
    fn lsp_frames_are_byte_length_delimited_and_bounded() {
        let message = json!({"jsonrpc":"2.0","id":1,"result":"中文🦀"});
        let mut frame = encode_frame(&message).unwrap();
        frame.extend(encode_frame(&message).unwrap());
        let mut reader = BufReader::new(frame.as_slice());
        assert_eq!(read_frame(&mut reader).unwrap(), message);
        assert_eq!(read_frame(&mut reader).unwrap(), message);
        for malformed in [
            b"Content-Length: 1\r\nContent-Length: 1\r\n\r\n{}".as_slice(),
            b"Content-Length: 99999999\r\n\r\n".as_slice(),
            b"Content-Length: 20\r\n\r\n{}".as_slice(),
            b"Content-Length: 0\r\n\r\n".as_slice(),
        ] {
            assert!(read_frame(&mut BufReader::new(malformed)).is_err());
        }
        assert!(read_frame(&mut BufReader::new(vec![b'a'; MAX_HEADER + 1].as_slice())).is_err());
    }

    #[test]
    fn lsp_locations_use_unsaved_text_and_reject_outside_and_invalid_positions() {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let path = root.join("中文 #.rs");
        std::fs::write(&path, "disk").unwrap();
        let path = dunce::canonicalize(&path).unwrap();
        let uri = file_uri(&path).unwrap();
        let current = Document {
            path: path.clone(),
            uri: uri.clone(),
            text: "🦀foo\r\n".into(),
            language_id: "rust".into(),
            version: 2,
        };
        let range = json!({"start":{"line":0,"character":2},"end":{"line":0,"character":5}});
        let result = parse_locations(&root,&BTreeMap::from([(current.path.clone(),current)]),&json!([
            {"uri":uri,"range":range},
            {"targetUri":uri,"targetRange":range,"targetSelectionRange":range},
            {"uri":uri,"range":{"start":{"line":0,"character":1},"end":{"line":0,"character":5}}},
            {"uri":"https://example.invalid/file.rs","range":range},
            {"uri":file_uri(root.parent().unwrap()).unwrap(),"range":range},
        ])).unwrap();
        assert_eq!(
            result.locations,
            vec![NavigationLocation {
                path,
                line: 1,
                column: 2,
                text_hash: navigation_text_hash("🦀foo\r\n"),
            }]
        );
        assert_eq!(result.rejected, 3);
        assert!(!result.truncated);
    }
    #[cfg(windows)]
    #[test]
    fn lsp_windows_file_uri_accepts_server_drive_letter_case_without_escaping_root() {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let path = root.join("sample.rs");
        std::fs::write(&path, "foo").unwrap();
        let uri = file_uri(&path).unwrap();
        let current = Document {
            path: path.clone(),
            uri: uri.clone(),
            text: "foo".into(),
            language_id: "rust".into(),
            version: 1,
        };
        let alternate = format!(
            "{}{}{}",
            &uri[..8],
            uri[8..9].to_ascii_lowercase(),
            &uri[9..]
        );
        let range = json!({"start":{"line":0,"character":0},"end":{"line":0,"character":3}});
        let result = parse_locations(
            &root,
            &BTreeMap::from([(current.path.clone(), current)]),
            &json!([{"uri":alternate,"range":range}]),
        )
        .unwrap();
        assert_eq!(result.locations.len(), 1);
        assert_eq!(result.locations[0].path, path);
        assert!(!lexical_workspace_path(
            &root,
            &root.join("..").join("outside.rs")
        ));
        assert!(!lexical_workspace_path(
            &root,
            &root.parent().unwrap().join("outside.rs")
        ));
    }

    #[test]
    fn lsp_real_process_reuses_session_and_cancels_blocked_requests() {
        let dir = tempfile::tempdir().unwrap();
        let executable = dir.path().join(if cfg!(windows) {
            "fixture-lsp.exe"
        } else {
            "fixture-lsp"
        });
        let source =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/native_lsp_server.rs");
        let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
        let build = windowless_command(rustc)
            .arg("--edition=2021")
            .arg(source)
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "fixture compile failed: {}",
            String::from_utf8_lossy(&build.stderr)
        );
        let root = dunce::canonicalize(dir.path()).unwrap();
        let path = root.join("中文 #.rs");
        std::fs::write(&path, "disk").unwrap();
        let canceled = AtomicBool::new(false);
        let timeout = Duration::from_secs(5);
        for mode in ["incremental", "full-sync"] {
            let launch = ReviewedLaunch::new(executable.clone(), vec![mode.into()]).unwrap();
            let mut session = LspSession::start(&root, &launch, timeout, &canceled).unwrap();
            assert!(session.supports(NavigationKind::Definition));
            // Exercise the first request through the portable adapter, then
            // reuse exactly the same session via the native navigation API.
            {
                use super::super::workspace::{
                    PreparedWorkspaceNavigation, WorkspaceNavigationRequest,
                };
                use crate::workspace_files::open_workspace_file_root;
                use sha2::{Digest, Sha256};
                let draft = "🦀foo\r\n";
                let request = WorkspaceNavigationRequest {
                    relative_path: "中文 #.rs".into(),
                    expected_sha256: hex::encode(Sha256::digest(b"disk")),
                    text: draft.into(),
                    caret_utf16: 2,
                    kind: NavigationKind::Definition,
                };
                let prepared = PreparedWorkspaceNavigation::prepare(
                    open_workspace_file_root(root.to_str().unwrap()).unwrap(),
                    request,
                )
                .unwrap();
                let portable = prepared.navigate(&mut session, timeout, &canceled).unwrap();
                assert_eq!(portable.locations.len(), 1);
                assert_eq!(portable.locations[0].relative_path, "中文 #.rs");
                assert_eq!(portable.locations[0].line, 0);
                assert_eq!(portable.locations[0].character, 2);
                assert_eq!(
                    portable.locations[0].sha256,
                    hex::encode(Sha256::digest(draft.as_bytes()))
                );
            }
            let refs = session
                .navigate(
                    NavigationKind::References,
                    &path,
                    "rust",
                    "🦀foo\r\n",
                    "🦀".len(),
                    timeout,
                    &canceled,
                )
                .unwrap();
            assert!(refs.locations.is_empty());
            let implementation = session
                .navigate(
                    NavigationKind::Implementation,
                    &path,
                    "rust",
                    "中文🦀foo\r\n",
                    "中文🦀".len(),
                    timeout,
                    &canceled,
                )
                .unwrap();
            assert_eq!(
                implementation.locations,
                vec![NavigationLocation {
                    path: path.clone(),
                    line: 1,
                    column: 4,
                    text_hash: navigation_text_hash("中文🦀foo\r\n"),
                }]
            );
            assert_eq!(implementation.rejected, 1);
            session.shutdown(timeout).unwrap();
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "disk");
        }

        let hung = ReviewedLaunch::new(executable.clone(), vec!["hang-init".into()]).unwrap();
        let started = Instant::now();
        let error = LspSession::start(&root, &hung, Duration::from_millis(200), &canceled)
            .err()
            .unwrap();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(5));
        let hung = ReviewedLaunch::new(executable, vec!["hang-query".into()]).unwrap();
        let mut session = LspSession::start(&root, &hung, timeout, &canceled).unwrap();
        let canceled = std::sync::Arc::new(AtomicBool::new(false));
        let flag = canceled.clone();
        let trigger = thread::spawn(move || {
            thread::sleep(Duration::from_millis(150));
            flag.store(true, Ordering::Release);
        });
        let started = Instant::now();
        let error = session
            .navigate(
                NavigationKind::Definition,
                &path,
                "rust",
                "🦀foo\r\n",
                "🦀".len(),
                timeout,
                &canceled,
            )
            .unwrap_err();
        trigger.join().unwrap();
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
        assert!(session.child.is_none());
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn lsp_incremental_changes_reconstruct_unicode_and_line_endings() {
        for (old, new) in [
            ("🦀foo\r\n", "中文🦀foo\r\n"),
            ("abc", "abc!"),
            ("abc!", "abc"),
            ("ab🦀cd", "ab🦁cd"),
            ("a\r\nb", "a\nb"),
            ("a\nb", "a\r\nb"),
            ("a\r\nb", "a\rXb"),
            ("", "中文"),
            ("中文", ""),
            ("unchanged", "unchanged"),
        ] {
            let edit = incremental_change(old, new).unwrap();
            let start =
                utf16_byte_offset(old, Position::parse(&edit["range"]["start"]).unwrap()).unwrap();
            let end =
                utf16_byte_offset(old, Position::parse(&edit["range"]["end"]).unwrap()).unwrap();
            let reconstructed = format!(
                "{}{}{}",
                &old[..start],
                edit["text"].as_str().unwrap(),
                &old[end..]
            );
            assert_eq!(reconstructed, new);
        }
        let minimal = incremental_change("🦀foo\r\n", "中文🦀foo\r\n").unwrap();
        assert_eq!(minimal["text"], "中文");
        assert_eq!(minimal["range"]["start"], minimal["range"]["end"]);
    }
}
