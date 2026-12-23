//! Optional local, pinned xterm2 AOT worker. The Host sends only an exact
//! retained recording on a private pipe; no shell, cwd, network or user
//! supplied executable paths. Missing or unsupported helpers fall back.
use super::*;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;

const VERSION: &str = "xterm2-portable-v1";
const MIN_INPUT: usize = 512 * 1024;
const MAX_INPUT: usize = 10 * 1024 * 1024;
const MAX_FRAME: usize = (1024 * 1024 + 2) / 3 * 4;
const MAX_BUNDLE: usize = 16 * 1024 * 1024;
const MAX_STDOUT: usize = MAX_BUNDLE + 1024 * 1024;
pub(in crate::terminal_host) const MAX_ACTIVE_WINDOWS: usize = 4;
const WORKER_TIMEOUT: Duration = Duration::from_millis(1800);
// A permit covers the input, process and result until actor consumption.
static PREPARE_SLOTS: std::sync::OnceLock<std::sync::Arc<tokio::sync::Semaphore>> =
    std::sync::OnceLock::new();

pub(in crate::terminal_host) fn try_prepare_slot() -> Option<tokio::sync::OwnedSemaphorePermit> {
    PREPARE_SLOTS
        .get_or_init(|| std::sync::Arc::new(tokio::sync::Semaphore::new(2)))
        .clone()
        .try_acquire_owned()
        .ok()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Bundle {
    version: String,
    cols: u16,
    rows: u16,
    input_bytes: usize,
    main_start: usize,
    main_total: usize,
    initial: String,
    pages: Vec<Page>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    start: usize,
    end: usize,
    frame: String,
}

fn valid_frame(frame: &str) -> bool {
    !frame.is_empty()
        && frame.len() <= MAX_FRAME
        && frame.len() % 4 == 0
        && frame
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=')
}

impl Bundle {
    fn validate(&self, input: usize, cols: u16, rows: u16) -> bool {
        if self.version != VERSION
            || self.input_bytes != input
            || self.cols != cols
            || self.rows != rows
            || self.main_start == 0
            || self.main_total > 40000
            || self.main_start >= self.main_total
            || self.main_total - self.main_start < rows as usize
            || self.main_total - self.main_start > 1024
            || self.pages.is_empty()
            || self.pages.len() > 2000
            || self.initial.len() >= (input + 2) / 3 * 4
            || !valid_frame(&self.initial)
        {
            return false;
        }
        let mut before = self.main_start;
        let mut size = self.initial.len();
        for page in &self.pages {
            if page.end != before
                || page.start >= before
                || before - page.start > 500
                || !valid_frame(&page.frame)
            {
                return false;
            }
            size += page.frame.len();
            if size > MAX_BUNDLE {
                return false;
            }
            before = page.start;
        }
        before == 0
    }
}

pub(in crate::terminal_host) fn helper_path() -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "alera-terminal-checkpoint.exe"
    } else {
        "alera-terminal-checkpoint"
    };
    let path = std::env::current_exe().ok()?.parent()?.join(name);
    path.is_file().then_some(path)
}

async fn compile_worker(
    path: &Path,
    first: &[u8],
    second: &[u8],
    cols: u16,
    rows: u16,
) -> Option<Bundle> {
    let len = first.len().checked_add(second.len())?;
    if !(MIN_INPUT..=MAX_INPUT).contains(&len)
        || !(1..=240).contains(&cols)
        || !(1..=120).contains(&rows)
    {
        return None;
    }
    tokio::time::timeout(WORKER_TIMEOUT, async {
        let mut command = Command::new(path);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
        let mut child = command.spawn().ok()?;
        let mut stdin = child.stdin.take()?;
        let stdout = child.stdout.take()?;
        let mut header = [0u8; 16];
        header[..4].copy_from_slice(b"ALVT");
        header[4..6].copy_from_slice(&1u16.to_le_bytes());
        header[6..8].copy_from_slice(&cols.to_le_bytes());
        header[8..10].copy_from_slice(&rows.to_le_bytes());
        header[12..16].copy_from_slice(&(len as u32).to_le_bytes());
        stdin.write_all(&header).await.ok()?;
        stdin.write_all(first).await.ok()?;
        stdin.write_all(second).await.ok()?;
        stdin.shutdown().await.ok()?;
        drop(stdin);
        let mut output = Vec::new();
        stdout
            .take((MAX_STDOUT + 1) as u64)
            .read_to_end(&mut output)
            .await
            .ok()?;
        if output.len() > MAX_STDOUT {
            return None;
        }
        if !child.wait().await.ok()?.success() {
            return None;
        }
        let bundle: Bundle = serde_json::from_slice(&output).ok()?;
        bundle.validate(len, cols, rows).then_some(bundle)
    })
    .await
    .ok()
    .flatten()
}

pub struct PortableHistoryWindow {
    client_id: Option<u64>,
    view_id: Option<String>,
    window_id: String,
    instance_id: u64,
    workspace_id: String,
    tab_id: String,
    start_cursor: u64,
    end_cursor: u64,
    cols: u16,
    rows: u16,
    geometry_revision: u64,
    main_start: usize,
    main_total: usize,
    initial: String,
    pages: Vec<Page>,
    last_used: std::time::Instant,
}

impl PortableHistoryWindow {
    pub(in crate::terminal_host) fn belongs_to(
        &self,
        client_id: u64,
        view_id: Option<&str>,
    ) -> bool {
        self.client_id == Some(client_id) && self.view_id.as_deref() == view_id
    }

    pub(in crate::terminal_host) fn available_for(
        &self,
        client_id: u64,
        view_id: Option<&str>,
    ) -> bool {
        self.client_id.is_none() || self.belongs_to(client_id, view_id)
    }

    pub(in crate::terminal_host) fn inactive_since(&self) -> Option<std::time::Instant> {
        self.client_id.is_none().then_some(self.last_used)
    }

    pub(in crate::terminal_host) fn release(
        &mut self,
        client_id: u64,
        view_id: Option<&str>,
        all: bool,
    ) {
        if self.client_id == Some(client_id) && (all || self.view_id.as_deref() == view_id) {
            self.client_id = None;
            self.view_id = None;
            self.window_id.clear();
            self.last_used = std::time::Instant::now();
        }
    }

    fn reusable(&self, session: &Session, start: u64, end: u64) -> bool {
        self.instance_id == session.instance_id
            && self.workspace_id == session.workspace_id
            && self.tab_id == session.tab_id
            && (self.cols, self.rows) == session.current_dims
            && self.geometry_revision == session.portable_geometry_revision
            && self.start_cursor == start
            && self.end_cursor <= end
            && end - self.end_cursor <= 128 * 1024
    }
}

/// Immutable recording captured under actor ownership. All VT parsing,
/// compression and bundle validation happen outside the actor.
pub(in crate::terminal_host) struct PortableCheckpointInput {
    bytes: Vec<u8>,
    instance_id: u64,
    workspace_id: String,
    tab_id: String,
    start_cursor: u64,
    end_cursor: u64,
    cols: u16,
    rows: u16,
    geometry_revision: u64,
}

impl PortableCheckpointInput {
    pub(in crate::terminal_host) async fn compile(
        self,
        path: PathBuf,
    ) -> Option<PortableHistoryWindow> {
        let bundle = compile_worker(&path, &self.bytes, &[], self.cols, self.rows).await?;
        Some(PortableHistoryWindow {
            client_id: None,
            view_id: None,
            window_id: String::new(),
            instance_id: self.instance_id,
            workspace_id: self.workspace_id,
            tab_id: self.tab_id,
            start_cursor: self.start_cursor,
            end_cursor: self.end_cursor,
            cols: self.cols,
            rows: self.rows,
            geometry_revision: self.geometry_revision,
            main_start: bundle.main_start,
            main_total: bundle.main_total,
            initial: bundle.initial,
            pages: bundle.pages,
            last_used: std::time::Instant::now(),
        })
    }
}

impl Session {
    pub(in crate::terminal_host) fn cancel_portable_prepare(&mut self, client_id: u64) {
        if self
            .portable_prepare
            .is_some_and(|(owner, _)| owner == client_id)
        {
            self.portable_prepare = None;
        }
    }

    pub(in crate::terminal_host) fn has_reusable_portable_checkpoint(
        &self,
        client_id: u64,
        view_id: Option<&str>,
        restore_bytes: usize,
    ) -> bool {
        let (a, b) = self.buffer.tail_slices(restore_bytes);
        let end = self.output_stream_range().1;
        let Some(start) = end.checked_sub((a.len() + b.len()) as u64) else {
            return false;
        };
        self.portable_history.as_ref().is_some_and(|window| {
            window.available_for(client_id, view_id) && window.reusable(self, start, end)
        })
    }

    pub(in crate::terminal_host) fn capture_portable_checkpoint(
        &self,
        restore_bytes: usize,
    ) -> Option<PortableCheckpointInput> {
        let (mode_prefix, a, b) = self.snapshot_tail_segments(restore_bytes);
        let raw_len = a.len().checked_add(b.len())?;
        let len = mode_prefix.len().checked_add(raw_len)?;
        let (cols, rows) = self.current_dims;
        if !self.running()
            || !(MIN_INPUT..=MAX_INPUT).contains(&len)
            || !(1..=240).contains(&cols)
            || !(1..=120).contains(&rows)
        {
            return None;
        }
        let end = self.output_stream_range().1;
        if end == u64::MAX {
            return None;
        }
        let mut bytes = Vec::with_capacity(len);
        bytes.extend_from_slice(&mode_prefix);
        bytes.extend_from_slice(a);
        bytes.extend_from_slice(b);
        Some(PortableCheckpointInput {
            bytes,
            instance_id: self.instance_id,
            workspace_id: self.workspace_id.clone(),
            tab_id: self.tab_id.clone(),
            start_cursor: end.checked_sub(raw_len as u64)?,
            end_cursor: end,
            cols,
            rows,
            geometry_revision: self.portable_geometry_revision,
        })
    }

    pub(in crate::terminal_host) fn install_portable_checkpoint(
        &mut self,
        window: PortableHistoryWindow,
        client_id: u64,
        view_id: Option<&str>,
        restore_bytes: usize,
    ) -> bool {
        let (a, b) = self.buffer.tail_slices(restore_bytes);
        let end = self.output_stream_range().1;
        let Some(start) = end.checked_sub((a.len() + b.len()) as u64) else {
            return false;
        };
        if !self.running()
            || !window.reusable(self, start, end)
            || self
                .portable_history
                .as_ref()
                .is_some_and(|w| !w.available_for(client_id, view_id))
        {
            return false;
        }
        self.portable_history = Some(window);
        true
    }

    #[cfg(test)]
    async fn mobile_portable_checkpoint_with_helper(
        &mut self,
        client_id: u64,
        view_id: Option<&str>,
        restore_bytes: usize,
        helper: Option<&Path>,
    ) -> Option<Value> {
        if !self.has_reusable_portable_checkpoint(client_id, view_id, restore_bytes) {
            let window = self
                .capture_portable_checkpoint(restore_bytes)?
                .compile(helper?.to_owned())
                .await?;
            if !self.install_portable_checkpoint(window, client_id, view_id, restore_bytes) {
                return None;
            }
        }
        self.mobile_portable_checkpoint(client_id, view_id, restore_bytes)
    }
    pub(in crate::terminal_host) fn release_portable_history(
        &mut self,
        client_id: u64,
        view_id: Option<&str>,
        all: bool,
    ) {
        if let Some(window) = &mut self.portable_history {
            window.release(client_id, view_id, all);
        }
    }

    // Attach itself never awaits an external parser.
    pub(in crate::terminal_host) fn mobile_portable_checkpoint(
        &mut self,
        client_id: u64,
        view_id: Option<&str>,
        restore_bytes: usize,
    ) -> Option<Value> {
        if !self.clients.contains(&client_id)
            || !self.has_reusable_portable_checkpoint(client_id, view_id, restore_bytes)
        {
            return None;
        }
        let (cols, rows) = self.current_dims;
        let (base, _) = self.output_stream_range();
        let mut payload = self.attachment_metadata(false);
        let window = self.portable_history.as_mut()?;
        // The checkpoint ended at a complete VT/UTF-8 boundary. A retained
        // exact range at the same geometry may append only its new bytes,
        // never reparse or retransmit the original recording.
        let (a, b) = self
            .buffer
            .range_slices((window.end_cursor - base) as usize, self.buffer.len());
        window.client_id = Some(client_id);
        window.view_id = view_id.map(str::to_owned);
        window.window_id = uuid::Uuid::new_v4().to_string();
        window.last_used = std::time::Instant::now();
        payload["snapshotMode"] = json!("portablePagedV1");
        payload["snapshotBase64"] = json!(encode_byte_slices(a, b));
        payload["portableCheckpoint"] = json!({
            "version": VERSION, "windowId": window.window_id, "instanceId": window.instance_id,
            "startCursor": window.start_cursor, "endCursor": window.end_cursor,
            "mainStart": window.main_start, "mainTotal": window.main_total,
            "cols": cols,"rows":rows,"frame": window.initial,
        });
        Some(payload)
    }

    pub(in crate::terminal_host) fn mobile_portable_history_page(
        &self,
        client_id: u64,
        restore_bytes: usize,
        payload: &Value,
    ) -> HostResult<Value> {
        let invalid = || HostError::state("Terminal checkpoint history unavailable or expired");
        let window = self.portable_history.as_ref().ok_or_else(invalid)?;
        let (first, second) = self.buffer.tail_slices(restore_bytes);
        let (_, end) = self.output_stream_range();
        let available_start = end.saturating_sub((first.len() + second.len()) as u64);
        if window.client_id != Some(client_id)
            || !self.clients.contains(&client_id)
            || window.instance_id != self.instance_id
            || window.workspace_id != self.workspace_id
            || window.tab_id != self.tab_id
            || window.start_cursor < available_start
            || window.end_cursor > end
            || window
                .view_id
                .as_deref()
                .is_some_and(|view| !self.has_view_lease(client_id, view))
            || payload.get("workspaceId").and_then(Value::as_str)
                != Some(self.workspace_id.as_str())
            || payload.get("tabId").and_then(Value::as_str) != Some(self.tab_id.as_str())
            || payload.get("sessionId").and_then(Value::as_str) != Some(self.id.as_str())
            || payload.get("windowId").and_then(Value::as_str) != Some(window.window_id.as_str())
        {
            return Err(invalid());
        }
        let before = payload
            .get("beforeRow")
            .and_then(Value::as_u64)
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(invalid)?;
        let page = window
            .pages
            .iter()
            .find(|p| p.end == before)
            .ok_or_else(invalid)?;
        Ok(json!({"encoding":"portableCellsV1","version":VERSION,
            "sessionId":self.id,"workspaceId":self.workspace_id,"tabId":self.tab_id,
            "windowId":window.window_id,"instanceId":window.instance_id,
            "mainStart":window.main_start,"mainTotal":window.main_total,
            "startRow":page.start,"endRow":page.end,"frame":page.frame,
            "hasEarlier":page.start>0,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_worker_bundle_cannot_escape_page_budget_or_order() {
        let mut bundle = Bundle {
            version: VERSION.into(),
            cols: 80,
            rows: 24,
            input_bytes: 600000,
            main_start: 600,
            main_total: 900,
            initial: "AAAA".into(),
            pages: vec![
                Page {
                    start: 100,
                    end: 600,
                    frame: "AAAA".into(),
                },
                Page {
                    start: 0,
                    end: 100,
                    frame: "AAAA".into(),
                },
            ],
        };
        assert!(bundle.validate(600000, 80, 24));
        bundle.pages[1].end = 101;
        assert!(!bundle.validate(600000, 80, 24));
        bundle.pages[1].end = 100;
        bundle.pages[0].frame = "!".repeat(MAX_FRAME + 1);
        assert!(!bundle.validate(600000, 80, 24));
    }

    #[tokio::test]
    async fn compiled_worker_protocol_on_request() {
        // Real AOT integration is opt-in for local conformance; ordinary
        // Cargo builds need neither Dart nor a bundled helper.
        let Some(path) = std::env::var_os("ALERA_TEST_CHECKPOINT_WORKER") else {
            return;
        };
        let recording = b"\x1b[31mrow abcdefghijklmnopqrstuvwxyz\x1b[0m\r\n".repeat(20000);
        let mut data = recording;
        data.extend_from_slice(b"\x1b[?1049h\x1b[?2004h\x1b[3;5Hworking");
        let bundle = compile_worker(Path::new(&path), &data[..300000], &data[300000..], 80, 24)
            .await
            .expect("real portable worker");
        assert!(bundle.initial.len() < 32000);
        assert!(bundle.main_start > 10000);
        assert!(bundle.pages.len() > 20);
    }

    #[tokio::test]
    async fn portable_checkpoint_warm_reopens_without_worker_and_revokes_old_window() {
        use crate::terminal_host::protocol::decode_bytes;
        let Some(path) = std::env::var_os("ALERA_TEST_CHECKPOINT_WORKER") else {
            return;
        };
        let mut session = super::super::tests::test_session();
        session.set_max_bytes(2 * 1024 * 1024);
        session.append_output(&b"\x1b[31mrow abcdefghijklmnopqrstuvwxyz\x1b[0m\r\n".repeat(20000));
        session.append_output(b"\x1b[?1049h\x1b[?2004h\x1b[3;5Hworking");
        session.attach(7);
        session.register_view_lease(7, "first");
        let first = session
            .mobile_portable_checkpoint_with_helper(
                7,
                Some("first"),
                2 * 1024 * 1024,
                Some(Path::new(&path)),
            )
            .await
            .unwrap();
        let initial = first["portableCheckpoint"].clone();
        let page_request = |state: &Value| {
            json!({
                "workspaceId":"workspace-1","tabId":"tab-1","sessionId":"session-1",
                "windowId":state["windowId"],"beforeRow":state["mainStart"],
            })
        };
        assert_eq!(first["snapshotBase64"], "");
        assert!(session
            .mobile_portable_history_page(7, 2 * 1024 * 1024, &page_request(&initial))
            .is_ok());
        assert!(session
            .mobile_portable_history_page(8, 2 * 1024 * 1024, &page_request(&initial))
            .is_err());
        assert!(session.release_view_lease(7, "first"));
        assert!(session
            .mobile_portable_history_page(7, 2 * 1024 * 1024, &page_request(&initial))
            .is_err());
        session.append_output(b"new");
        session.attach(8);
        session.register_view_lease(8, "second");
        let second = session
            .mobile_portable_checkpoint_with_helper(8, Some("second"), 2 * 1024 * 1024, None)
            .await
            .unwrap();
        let next = &second["portableCheckpoint"];
        assert_eq!(next["frame"], initial["frame"]);
        assert_ne!(next["windowId"], initial["windowId"]);
        assert_eq!(decode_bytes(second.get("snapshotBase64")).unwrap(), b"new");
        assert!(session
            .mobile_portable_history_page(8, 2 * 1024 * 1024, &page_request(&initial))
            .is_err());
        assert!(session
            .mobile_portable_history_page(8, 2 * 1024 * 1024, &page_request(next))
            .is_ok());
        session.release_view_lease(8, "second");
        session.append_output(b"more");
        session.attach(8);
        let third = session
            .mobile_portable_checkpoint_with_helper(8, None, 2 * 1024 * 1024, None)
            .await
            .unwrap();
        assert_eq!(
            decode_bytes(third.get("snapshotBase64")).unwrap(),
            b"newmore"
        );
        session.current_dims = (42, 32);
        assert!(session
            .mobile_portable_checkpoint_with_helper(8, None, 2 * 1024 * 1024, None)
            .await
            .is_none());
    }
}
