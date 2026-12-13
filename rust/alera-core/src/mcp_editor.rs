//! Window-bound identities and bounded read-only inspection of Native editor buffers.
use serde_json::{json, Value};

/// Global Management Agents have no caller workspace. Only the read-only,
/// window-bound native Editor catalog may carry an empty workspace identity:
/// its response must identify the actual active workspace. All targeted
/// reads, navigation, settings and mutations still require a concrete ID.
pub fn valid_native_ui_workspace_scope(workspace_id: &str, action: &str) -> bool {
    if workspace_id.is_empty() {
        return action == "list_native_editor_tabs";
    }
    workspace_id.len() <= 128
        && workspace_id.bytes().all(|b|
            b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

#[cfg(test)]
#[test]
fn native_ui_global_workspace_scope_is_catalog_only() {
    assert!(valid_native_ui_workspace_scope("", "list_native_editor_tabs"));
    for action in ["open_file", "reveal_file", "focus_workspace", "select_tab",
        "read_editor_tab", "search_editor_tab", "update_setting", "create_workspace",
        "open_git_graph", "compare_branches", "focus_agent", "open_settings", "unknown"] {
        assert!(!valid_native_ui_workspace_scope("", action));
        assert!(valid_native_ui_workspace_scope("workspace-1", action));
    }
    for invalid in ["../other", " ", "\n", "a/b"] {
        assert!(!valid_native_ui_workspace_scope(invalid, "list_native_editor_tabs"));
    }
    assert!(!valid_native_ui_workspace_scope(&"x".repeat(129), "list_native_editor_tabs"));
}

/// PDF search continuation is tied to an open viewer document revision.
/// `start` requests the first batch; subsequent cursors are canonical.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PdfSearchCursor {
    revision: Option<u128>,
    start_page: u64,
}

/// Bounded live Git history search continuation. The UI verifies the overlap
/// anchor and the Host checks typed receipts and forward progress.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GitHistorySearchCursor {
    revision: Option<u128>,
    start: u64,
}

impl GitHistorySearchCursor {
    const MAX_UNITS: u64 = 16384;
    const MAX_BATCH: u64 = 32;

    pub fn parse(raw: &str) -> Option<Self> {
        if raw == "start" { return Some(Self { revision: None, start: 1 }); }
        let mut parts = raw.split(':');
        let revision = PdfSearchCursor::revision(parts.next()?)?;
        let number = parts.next()?;
        let start: u64 = number.parse().ok()?;
        PdfSearchCursor::revision(parts.next()?)?;
        if parts.next().is_some() || number != start.to_string() || !(2..=Self::MAX_UNITS).contains(&start) { return None; }
        Some(Self { revision: Some(revision), start })
    }

    pub fn validate_result(self, value: &Value) -> bool {
        let Some(object) = value.as_object() else { return false; };
        let Some(revision) = value["revision"].as_str().and_then(PdfSearchCursor::revision) else { return false; };
        let Some(scanned) = value["scannedUnits"].as_u64().filter(|n| *n <= Self::MAX_BATCH) else { return false; };
        if self.revision.is_some_and(|expected| expected != revision) || value["startUnit"].as_u64() != Some(self.start)
            || self.start + scanned > Self::MAX_UNITS + 1 || value["dirty"] != false
            || !object.contains_key("nextGitCursor") || (scanned == 0 && self.start != 1)
            || object.keys().any(|key| !matches!(key.as_str(), "found" | "dirty" | "revision" | "startUnit" | "scannedUnits" | "nextGitCursor" | "unitNumber" | "commitId" | "snippet" | "line" | "column")) { return false; }
        match value["found"].as_bool() {
            Some(true) => object.len() == 11 && scanned > 0 && value["nextGitCursor"].is_null()
                && value["unitNumber"].as_u64() == Some(self.start + scanned - 1)
                && value["commitId"].as_str().is_some_and(|s| matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit()))
                && value["snippet"].as_str().is_some_and(|s| !s.is_empty() && s.chars().count() <= 512)
                && ["line", "column"].iter().all(|key| value[*key].as_u64().is_some_and(|n| (1..=16_777_216).contains(&n))),
            Some(false) if object.len() == 6 => value["nextGitCursor"].is_null() || (scanned > 0 && value["nextGitCursor"].as_str().and_then(Self::parse).is_some_and(|next| next.revision == Some(revision) && next.start == self.start + scanned)),
            _ => false,
        }
    }
}

#[cfg(test)]
#[test]
fn git_history_cursor_requires_progress_and_same_revision() {
    let revision = "0123456789abcdef0123456789abcdef";
    let anchor = "abcdef0123456789abcdef0123456789";
    let cursor = GitHistorySearchCursor::parse("start").unwrap();
    let mut miss = json!({"found":false,"dirty":false,"revision":revision,"startUnit":1,"scannedUnits":32,"nextGitCursor":format!("{revision}:33:{anchor}")});
    assert!(cursor.validate_result(&miss));
    miss["nextGitCursor"] = json!(format!("{revision}:34:{anchor}"));
    assert!(!cursor.validate_result(&miss));
    assert!(!cursor.validate_result(&json!({"found":false,"dirty":false})));
    let next = GitHistorySearchCursor::parse(&format!("{revision}:33:{anchor}")).unwrap();
    miss["startUnit"] = json!(33);
    miss["nextGitCursor"] = json!(format!("{revision}:65:{anchor}"));
    assert!(next.validate_result(&miss));
    miss["revision"] = json!(anchor);
    assert!(!next.validate_result(&miss));
}

/// File-wise Git Diff continuation. The count of incomplete file previews is
/// carried forward, so a final miss cannot hide earlier truncated patches.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GitDiffSearchCursor {
    revision: Option<u128>,
    start: u64,
    incomplete: u64,
}

impl GitDiffSearchCursor {
    const MAX_UNITS: u64 = 16384;
    const MAX_BATCH: u64 = 8;

    pub fn parse(raw: &str) -> Option<Self> {
        if raw == "start" { return Some(Self { revision: None, start: 1, incomplete: 0 }); }
        let mut parts = raw.split(':');
        let revision = PdfSearchCursor::revision(parts.next()?)?;
        let number = parts.next()?;
        let start: u64 = number.parse().ok()?;
        PdfSearchCursor::revision(parts.next()?)?;
        let count = parts.next()?;
        let incomplete: u64 = count.parse().ok()?;
        if parts.next().is_some() || number != start.to_string() || count != incomplete.to_string()
            || !(2..=Self::MAX_UNITS).contains(&start) || incomplete >= start { return None; }
        Some(Self { revision: Some(revision), start, incomplete })
    }

    pub fn validate_result(self, value: &Value) -> bool {
        let Some(object) = value.as_object() else { return false; };
        let Some(revision) = value["revision"].as_str().and_then(PdfSearchCursor::revision) else { return false; };
        let Some(scanned) = value["scannedUnits"].as_u64().filter(|n| *n <= Self::MAX_BATCH) else { return false; };
        let Some(total) = value["unitCount"].as_u64().filter(|n| *n <= Self::MAX_UNITS) else { return false; };
        let Some(incomplete) = value["incompleteUnits"].as_u64().filter(|n| *n >= self.incomplete && *n <= self.incomplete + scanned) else { return false; };
        let next = self.start + scanned;
        if self.revision.is_some_and(|expected| expected != revision) || value["startUnit"].as_u64() != Some(self.start)
            || next > total + 1 || value["dirty"] != false || (scanned == 0 && (self.start != 1 || total != 0))
            || !object.contains_key("nextGitDiffCursor")
            || object.keys().any(|key| !matches!(key.as_str(), "found" | "dirty" | "revision" | "startUnit" | "scannedUnits" | "unitCount" | "incompleteUnits" | "nextGitDiffCursor" | "unitNumber" | "filePath" | "snippet" | "line" | "column")) { return false; }
        match value["found"].as_bool() {
            Some(true) => object.len() == 13 && scanned > 0 && value["nextGitDiffCursor"].is_null()
                && value["unitNumber"].as_u64() == Some(next - 1)
                && value["filePath"].as_str().is_some_and(|s| !s.is_empty() && s.chars().count() <= 1024 && !s.contains(['\\', ':', '\0']) && s.split('/').all(|p| !p.is_empty() && p != "." && p != ".."))
                && value["snippet"].as_str().is_some_and(|s| !s.is_empty() && s.chars().count() <= 512)
                && ["line", "column"].iter().all(|key| value[*key].as_u64().is_some_and(|n| (1..=16_777_216).contains(&n))),
            Some(false) if object.len() == 8 => {
                if next == total + 1 { value["nextGitDiffCursor"].is_null() }
                else { scanned > 0 && value["nextGitDiffCursor"].as_str().and_then(Self::parse).is_some_and(|cursor| cursor.revision == Some(revision) && cursor.start == next && cursor.incomplete == incomplete) }
            }
            _ => false,
        }
    }
}

#[cfg(test)]
#[test]
fn git_diff_cursor_preserves_incomplete_files_and_requires_contiguous_progress() {
    let rev = "0123456789abcdef0123456789abcdef";
    let anchor = "abcdef0123456789abcdef0123456789";
    let first = GitDiffSearchCursor::parse("start").unwrap();
    let mut miss = json!({"found":false,"dirty":false,"revision":rev,"startUnit":1,"scannedUnits":8,"unitCount":12,"incompleteUnits":1,"nextGitDiffCursor":format!("{rev}:9:{anchor}:1")});
    assert!(first.validate_result(&miss));
    miss["nextGitDiffCursor"] = Value::Null;
    assert!(!first.validate_result(&miss));
    let second = GitDiffSearchCursor::parse(&format!("{rev}:9:{anchor}:1")).unwrap();
    miss["startUnit"] = json!(9);
    miss["scannedUnits"] = json!(4);
    assert!(second.validate_result(&miss));
    miss["incompleteUnits"] = json!(0);
    assert!(!second.validate_result(&miss));
    assert!(GitDiffSearchCursor::parse(&format!("{rev}:9:{anchor}:9")).is_none());
}

impl PdfSearchCursor {
    pub const MAX_PAGES: u64 = 16_777_216;
    pub const MAX_BATCH: u64 = 16;

    fn revision(raw: &str) -> Option<u128> {
        if raw.len() != 32 || !raw.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
            return None;
        }
        u128::from_str_radix(raw, 16).ok()
    }

    pub fn parse(raw: &str) -> Option<Self> {
        if raw == "start" {
            return Some(Self { revision: None, start_page: 1 });
        }
        let (revision, page) = raw.split_once(':')?;
        let start_page: u64 = page.parse().ok()?;
        if !(2..=Self::MAX_PAGES).contains(&start_page) || page != start_page.to_string() {
            return None;
        }
        Some(Self { revision: Some(Self::revision(revision)?), start_page })
    }

    /// Require complete, contiguous, forward-progressing typed receipts.
    /// Old prefix-only viewers must not masquerade as a complete PDF miss.
    pub fn validate_result(self, value: &Value) -> bool {
        let Some(object) = value.as_object() else { return false; };
        let Some(revision) = value["revision"].as_str().and_then(Self::revision) else { return false; };
        let Some(page_count) = value["pageCount"].as_u64().filter(|n| (1..=Self::MAX_PAGES).contains(n)) else { return false; };
        let Some(scanned) = value["scannedPages"].as_u64().filter(|n| (1..=Self::MAX_BATCH).contains(n)) else { return false; };
        let last = self.start_page + scanned - 1;
        if self.revision.is_some_and(|expected| expected != revision)
            || value["startPage"].as_u64() != Some(self.start_page)
            || last > page_count || value["dirty"] != false
            || !object.contains_key("nextPdfCursor")
            || object.keys().any(|key| !matches!(key.as_str(), "found" | "dirty" | "revision" | "startPage" | "scannedPages" | "pageCount" | "nextPdfCursor" | "pageNumber" | "snippet" | "line" | "column")) {
            return false;
        }
        match value["found"].as_bool() {
            Some(true) => object.len() == 11 && value["nextPdfCursor"].is_null()
                && value["pageNumber"].as_u64() == Some(last)
                && value["snippet"].as_str().is_some_and(|s| !s.is_empty() && s.chars().count() <= 512)
                && ["line", "column"].iter().all(|key| value[*key].as_u64().is_some_and(|n| (1..=16_777_216).contains(&n))),
            Some(false) if object.len() == 7 => {
                if last == page_count { value["nextPdfCursor"].is_null() }
                else { value["nextPdfCursor"].as_str().is_some_and(|next| next == format!("{revision:032x}:{}", last + 1)) }
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod pdf_search_cursor_tests {
    use super::*;

    #[test]
    fn pdf_batches_reject_skipped_pages_wrong_revision_and_legacy_misses() {
        let revision = "0123456789abcdef0123456789abcdef";
        let cursor = PdfSearchCursor::parse("start").unwrap();
        let mut miss = json!({"found":false,"dirty":false,"revision":revision,
            "startPage":1,"scannedPages":16,"pageCount":145,
            "nextPdfCursor":format!("{revision}:17")});
        assert!(cursor.validate_result(&miss));
        assert!(!cursor.validate_result(&json!({"found":false,"dirty":false})));
        miss["nextPdfCursor"] = Value::Null;
        assert!(!cursor.validate_result(&miss));
        miss["nextPdfCursor"] = json!(format!("{revision}:18"));
        assert!(!cursor.validate_result(&miss));
        let next = PdfSearchCursor::parse(&format!("{revision}:17")).unwrap();
        assert!(!next.validate_result(&miss));
        miss["startPage"] = json!(17);
        miss["nextPdfCursor"] = json!(format!("{revision}:33"));
        assert!(next.validate_result(&miss));
        miss["revision"] = json!("ffffffffffffffffffffffffffffffff");
        assert!(!next.validate_result(&miss));
        assert!(PdfSearchCursor::parse(&format!("{revision}:01")).is_none());
        assert!(PdfSearchCursor::parse(&format!("{revision}:0")).is_none());
        assert!(PdfSearchCursor::parse(&format!("{revision}:16777217")).is_none());
        let last = PdfSearchCursor::parse(&format!("{revision}:145")).unwrap();
        let hit = json!({"found":true,"dirty":false,"revision":revision,"startPage":145,
            "scannedPages":1,"pageCount":145,"nextPdfCursor":null,"pageNumber":145,
            "snippet":"正文😀","line":1,"column":1});
        assert!(last.validate_result(&hit));
    }
}

pub const NATIVE_EDITOR_PREFIX: &str = "gpui-editor:";
// 72 editor + 8 file diff + 8 branch diff + 16 original + 8 conflict + 1 graph.
pub const MAX_NATIVE_EDITOR_TABS: usize = 113;
// Leave room for the typed relay envelope inside the existing 16 KiB frame.
const MAX_NATIVE_CATALOG_BYTES: usize = 15 * 1024;
pub const NATIVE_DIFF_PREFIX: &str = "gpui-diff:";
pub const NATIVE_RANGE_PREFIX: &str = "gpui-range:";
pub const NATIVE_ORIGINAL_PREFIX: &str = "gpui-original:";
pub const NATIVE_CONFLICT_PREFIX: &str = "gpui-conflict:";
pub const NATIVE_HISTORY_PREFIX: &str = "gpui-history:";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeContentKind {
    Editor,
    FileDiff,
    BranchDiff,
    GitOriginal,
    ConflictDiff,
    GitHistory,
}

impl NativeContentKind {
    pub fn from_catalog(value: &Value) -> Option<Self> {
        match value.get("kind") {
            None => Some(Self::Editor),
            Some(value) => match value.as_str()? {
                "gitFileCompare" => Some(Self::FileDiff),
                "gitBranchCompare" => Some(Self::BranchDiff),
                "gitOriginal" => Some(Self::GitOriginal),
                "gitConflictCompare" => Some(Self::ConflictDiff),
                "gitHistory" => Some(Self::GitHistory),
                _ => None,
            },
        }
    }
    pub fn catalog_kind(self) -> &'static str {
        match self {
            Self::Editor => "editor",
            Self::FileDiff => "gitFileCompare",
            Self::BranchDiff => "gitBranchCompare",
            Self::GitOriginal => "gitOriginal",
            Self::ConflictDiff => "gitConflictCompare",
            Self::GitHistory => "gitHistory",
        }
    }
    pub fn tab_kind(self) -> &'static str {
        match self {
            Self::Editor => "editor",
            Self::GitHistory => "gitHistory",
            _ => "gitDiff",
        }
    }
    pub fn snapshot_coverage(self) -> &'static str {
        match self {
            Self::GitOriginal => "loadedOriginalSnapshot",
            Self::ConflictDiff => "loadedConflictSnapshot",
            Self::GitHistory => "loadedGitHistoryRows",
            Self::Editor => "liveEditorBuffer",
            _ => "loadedDiffSnapshot",
        }
    }

    fn prefix(self) -> &'static str {
        match self {
            Self::Editor => NATIVE_EDITOR_PREFIX,
            Self::FileDiff => NATIVE_DIFF_PREFIX,
            Self::BranchDiff => NATIVE_RANGE_PREFIX,
            Self::GitOriginal => NATIVE_ORIGINAL_PREFIX,
            Self::ConflictDiff => NATIVE_CONFLICT_PREFIX,
            Self::GitHistory => NATIVE_HISTORY_PREFIX,
        }
    }
}

/// Non-reused identity for a singleton native Tab. Closing retires the
/// instance even when its underlying sidebar data remains loaded.
#[derive(Debug, Default)]
pub struct NativeOpenInstance {
    next: u64,
    current: Option<u64>,
}
impl NativeOpenInstance {
    pub fn set_open(&mut self, open: bool) {
        if !open {
            self.current = None;
        } else if self.current.is_none() {
            if let Some(next) = self.next.checked_add(1) {
                self.next = next;
                self.current = Some(next);
            }
        }
    }
    pub fn current(&self) -> Option<u64> {
        self.current
    }
}

pub fn is_native_content_id(id: &str) -> bool {
    [
        NATIVE_EDITOR_PREFIX,
        NATIVE_DIFF_PREFIX,
        NATIVE_RANGE_PREFIX,
        NATIVE_ORIGINAL_PREFIX,
        NATIVE_CONFLICT_PREFIX,
        NATIVE_HISTORY_PREFIX,
    ]
    .iter()
    .any(|p| id.starts_with(p))
}

pub fn native_content_id(window: &str, kind: NativeContentKind, instance: u64) -> Option<String> {
    let id = format!("{}{window}:{instance}", kind.prefix());
    parse_native_content_id(&id)?;
    Some(id)
}

pub fn parse_native_content_id(id: &str) -> Option<(&str, NativeContentKind, u64)> {
    let kind = [
        NativeContentKind::Editor,
        NativeContentKind::FileDiff,
        NativeContentKind::BranchDiff,
        NativeContentKind::GitOriginal,
        NativeContentKind::ConflictDiff,
        NativeContentKind::GitHistory,
    ]
    .into_iter()
    .find(|kind| id.starts_with(kind.prefix()))?;
    let (window, instance) = parse_native_instance(id, kind.prefix())?;
    Some((window, kind, instance))
}
pub const MAX_EDITOR_CHARS: usize = 16_777_216;

pub fn native_editor_id(window: &str, instance: u64) -> Option<String> {
    let id = format!("{NATIVE_EDITOR_PREFIX}{window}:{instance}");
    parse_native_editor_id(&id)?;
    Some(id)
}

pub fn parse_native_editor_id(id: &str) -> Option<(&str, u64)> {
    parse_native_instance(id, NATIVE_EDITOR_PREFIX)
}

fn parse_native_instance<'a>(id: &'a str, prefix: &str) -> Option<(&'a str, u64)> {
    if id.len() > 128 {
        return None;
    }
    let (window, number) = id.strip_prefix(prefix)?.rsplit_once(':')?;
    if !window.starts_with("native-")
        || window.len() <= 7
        || !window
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        || number.starts_with('0')
        || !number.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let instance = number.parse::<u64>().ok().filter(|n| *n > 0)?;
    Some((window, instance))
}

/// Metadata only; the exact content stays with its live window owner.
pub fn native_editor_catalog_title(text: &str) -> String {
    let mut title = String::new();
    let mut encoded_bytes = 0;
    for ch in text.chars().filter(|ch| !ch.is_control()) {
        // Bound the escaped title as well as UTF-8 so a full catalog fits
        // the existing 16 KiB native relay frame.
        let bytes = if matches!(ch, '"' | '\\') {
            2
        } else {
            ch.len_utf8()
        };
        if encoded_bytes + bytes > 64 {
            break;
        }
        encoded_bytes += bytes;
        title.push(ch);
    }
    if title.is_empty() {
        "Untitled".into()
    } else {
        title
    }
}

pub fn validate_native_editor_catalog(value: &Value) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    if object.len() != 2
        || !value["workspaceId"]
            .as_str()
            .is_some_and(|id| !id.is_empty() && id.len() <= 128)
    {
        return false;
    }
    let Some(items) = value["items"].as_array() else {
        return false;
    };
    if items.len() > MAX_NATIVE_EDITOR_TABS
        || serde_json::to_vec(value).map_or(true, |bytes| bytes.len() > MAX_NATIVE_CATALOG_BYTES)
    {
        return false;
    }
    let mut ids = std::collections::HashSet::new();
    items.iter().all(|item| {
        let Some(kind) = NativeContentKind::from_catalog(item) else {
            return false;
        };
        item.as_object().is_some_and(|o| {
            o.len()
                == if kind == NativeContentKind::Editor {
                    3
                } else {
                    4
                }
        }) && item["instance"]
            .as_u64()
            .is_some_and(|n| n > 0 && ids.insert((kind.catalog_kind(), n)))
            && item["title"]
                .as_str()
                .is_some_and(|s| !s.is_empty() && s.len() <= 64 && !s.chars().any(char::is_control))
            && item["dirty"].as_bool().is_some()
            && (kind == NativeContentKind::Editor || item["dirty"] == false)
    })
}

/// Unicode scalar pagination; no focus, disk reads, or buffer mutation.
pub fn native_editor_read(text: &str, dirty: bool, offset: u64, max_chars: u64) -> Option<Value> {
    if offset > MAX_EDITOR_CHARS as u64 || !(1..=1024).contains(&max_chars) {
        return None;
    }
    let total = text.chars().count();
    if total > MAX_EDITOR_CHARS || offset as usize > total {
        return None;
    }
    let page: String = text
        .chars()
        .skip(offset as usize)
        .take(max_chars as usize)
        .collect();
    let end = (offset as usize + max_chars as usize).min(total);
    Some(
        json!({"text":page,"offset":offset,"nextOffset":(end < total).then_some(end),
        "totalChars":total,"dirty":dirty}),
    )
}

/// Exact literal Unicode lowercase matching. Preserve original scalar
/// boundaries and line/column even when lowercase expands a character.
pub fn native_editor_search(text: &str, dirty: bool, query: &str) -> Option<Value> {
    if query.trim().is_empty() || query.len() > 512 || text.len() > MAX_EDITOR_CHARS * 4 {
        return None;
    }
    let needle: String = query.chars().flat_map(char::to_lowercase).collect();
    let lowered: String = text.chars().flat_map(char::to_lowercase).collect();
    let Some(hit) = lowered.find(&needle) else {
        return Some(json!({"found":false,"dirty":dirty}));
    };
    let mut folded_offset = 0usize;
    let mut line = 1usize;
    let mut column = 1usize;
    let mut match_start = None;
    let mut match_end = None;
    for (index, ch) in text.char_indices() {
        let next = folded_offset + ch.to_lowercase().map(char::len_utf8).sum::<usize>();
        if match_start.is_none() && next > hit {
            match_start = Some(index);
        }
        if match_start.is_some() {
            if next >= hit + needle.len() {
                match_end = Some(index + ch.len_utf8());
                break;
            }
        } else if ch == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
        folded_offset = next;
    }
    let start = match_start?;
    let end = match_end?;
    let prefix = text[..start]
        .char_indices()
        .rev()
        .nth(79)
        .map(|(i, _)| i)
        .unwrap_or(0);
    let suffix = text[end..]
        .char_indices()
        .nth(80)
        .map(|(i, _)| end + i)
        .unwrap_or(text.len());
    let snippet: String = text[prefix..suffix].chars().take(512).collect();
    Some(json!({"found":true,"snippet":snippet,"line":line,"column":column,"dirty":dirty}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_editor_id_is_bound_to_exact_window_and_instance() {
        let id = native_editor_id("native-123-456", 7).unwrap();
        assert_eq!(parse_native_editor_id(&id), Some(("native-123-456", 7)));
        for bad in [
            "gpui-editor:classic-1:7",
            "gpui-editor:native-1:0",
            "gpui-editor:native-1:07",
            "gpui-editor:native-1:7:8",
            "gpui-editor:native-1:+7",
            "gpui-editor:native-:7",
        ] {
            assert!(parse_native_editor_id(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn diff_identity_is_distinct_from_editor_and_other_diff_kind() {
        let window = "native-1";
        let editor = native_content_id(window, NativeContentKind::Editor, 7).unwrap();
        let diff = native_content_id(window, NativeContentKind::FileDiff, 7).unwrap();
        let range = native_content_id(window, NativeContentKind::BranchDiff, 7).unwrap();
        assert_ne!(editor, diff);
        assert_ne!(diff, range);
        assert_eq!(
            parse_native_content_id(&diff),
            Some((window, NativeContentKind::FileDiff, 7))
        );
        assert!(parse_native_editor_id(&diff).is_none());
        let mut catalog = json!({"workspaceId":"w","items":[{"instance":7,"title":"editor","dirty":true},{"instance":7,"title":"diff","dirty":false,"kind":"gitFileCompare"},{"instance":7,"title":"range","dirty":false,"kind":"gitBranchCompare"}]});
        assert!(validate_native_editor_catalog(&catalog));
        catalog["items"][2]["kind"] = json!("gitFileCompare");
        assert!(!validate_native_editor_catalog(&catalog));
        catalog["items"][2]["kind"] = json!("unexpected");
        assert!(!validate_native_editor_catalog(&catalog));
    }

    #[test]
    fn git_original_identity_catalog_and_frame_are_bounded() {
        let id = native_content_id("native-1", NativeContentKind::GitOriginal, 7).unwrap();
        assert_eq!(
            parse_native_content_id(&id),
            Some(("native-1", NativeContentKind::GitOriginal, 7))
        );
        assert!(is_native_content_id(&id));
        assert!(parse_native_editor_id(&id).is_none());
        assert_ne!(
            id,
            native_content_id("native-1", NativeContentKind::FileDiff, 7).unwrap()
        );
        assert_eq!(NativeContentKind::GitOriginal.tab_kind(), "gitDiff");
        assert_eq!(
            NativeContentKind::GitOriginal.snapshot_coverage(),
            "loadedOriginalSnapshot"
        );
        let title = native_editor_catalog_title(&char::from(34).to_string().repeat(64));
        assert!(serde_json::to_vec(&title).unwrap().len() <= 66);
        let mut items = Vec::new();
        for (kind, count) in [
            (NativeContentKind::Editor, 72),
            (NativeContentKind::FileDiff, 8),
            (NativeContentKind::BranchDiff, 8),
            (NativeContentKind::GitOriginal, 16),
            (NativeContentKind::ConflictDiff, 8),
            (NativeContentKind::GitHistory, 1),
        ] {
            for i in 0..count {
                let mut item = json!({"instance":u64::MAX-i as u64,"title":title,"dirty":false});
                if kind != NativeContentKind::Editor {
                    item["kind"] = json!(kind.catalog_kind());
                }
                items.push(item);
            }
        }
        assert_eq!(items.len(), MAX_NATIVE_EDITOR_TABS);
        let mut catalog = json!({"workspaceId":"w".repeat(128),"items":items});
        assert!(validate_native_editor_catalog(&catalog));
        assert!(serde_json::to_vec(&catalog).unwrap().len() < 16 * 1024 - 512);
        catalog["items"][MAX_NATIVE_EDITOR_TABS - 1]["dirty"] = json!(true);
        assert!(!validate_native_editor_catalog(&catalog));
    }

    #[test]
    fn native_history_lifetime_and_distinct_identity() {
        let mut life = NativeOpenInstance::default();
        assert!(life.current().is_none());
        life.set_open(true);
        let first = life.current().unwrap();
        life.set_open(true);
        assert_eq!(life.current(), Some(first));
        life.set_open(false);
        assert!(life.current().is_none());
        life.set_open(true);
        let second = life.current().unwrap();
        assert!(second > first);
        let id = native_content_id("native-1", NativeContentKind::GitHistory, second).unwrap();
        assert_eq!(
            parse_native_content_id(&id),
            Some(("native-1", NativeContentKind::GitHistory, second))
        );
        assert_eq!(NativeContentKind::GitHistory.tab_kind(), "gitHistory");
        assert_eq!(
            NativeContentKind::GitHistory.snapshot_coverage(),
            "loadedGitHistoryRows"
        );
        assert_ne!(
            id,
            native_content_id("native-1", NativeContentKind::ConflictDiff, second).unwrap()
        );
    }

    #[test]
    fn conflict_identity_is_separate_and_catalog_rejects_oversized_frame() {
        let id = native_content_id("native-1", NativeContentKind::ConflictDiff, 7).unwrap();
        assert_eq!(
            parse_native_content_id(&id),
            Some(("native-1", NativeContentKind::ConflictDiff, 7))
        );
        assert!(is_native_content_id(&id));
        assert_ne!(
            id,
            native_content_id("native-1", NativeContentKind::GitOriginal, 7).unwrap()
        );
        assert_eq!(
            NativeContentKind::ConflictDiff.snapshot_coverage(),
            "loadedConflictSnapshot"
        );
        let mut catalog = json!({"workspaceId":"w","items":[{"instance":7,"title":"conflict","kind":"gitConflictCompare","dirty":false}]});
        assert!(validate_native_editor_catalog(&catalog));
        catalog["items"][0]["dirty"] = json!(true);
        assert!(!validate_native_editor_catalog(&catalog));
        let items = (0..MAX_NATIVE_EDITOR_TABS)
            .map(|i| {
                json!({
                    "instance":u64::MAX-i as u64,"title":char::from(34).to_string().repeat(64),
                    "kind":"gitConflictCompare","dirty":false
                })
            })
            .collect::<Vec<_>>();
        assert!(!validate_native_editor_catalog(
            &json!({"workspaceId":"w","items":items})
        ));
    }

    #[test]
    fn native_editor_catalog_is_bounded_and_contains_only_metadata() {
        let item = json!({"instance":1,"title":"未存檔","dirty":true});
        let catalog = json!({"workspaceId":"w","items":[item.clone()]});
        assert!(validate_native_editor_catalog(&catalog));
        assert!(!validate_native_editor_catalog(
            &json!({"workspaceId":"w","items":[item.clone(),item]})
        ));
        assert!(!validate_native_editor_catalog(
            &json!({"workspaceId":"w","items":[{"instance":1,"title":"a","dirty":true,"text":"secret"}]})
        ));
        assert!(native_editor_catalog_title(&"😀".repeat(100)).len() <= 64);
        assert_eq!(native_editor_catalog_title("\n\r"), "Untitled");
    }

    #[test]
    fn native_editor_reads_unicode_and_searches_unsaved_content() {
        assert_eq!(
            native_editor_read("甲😀乙", true, 1, 1).unwrap(),
            json!({"text":"😀","offset":1,"nextOffset":2,"totalChars":3,"dirty":true})
        );
        assert!(native_editor_read("甲", false, 2, 1).is_none());
        assert_eq!(
            native_editor_read("", false, 0, 1).unwrap()["nextOffset"],
            Value::Null
        );
        let hit = native_editor_search("first\n😀Rust 編譯錯誤", true, "rust 編譯錯誤").unwrap();
        assert_eq!(hit["line"], 2);
        assert_eq!(hit["column"], 2);
        assert_eq!(hit["dirty"], true);
        assert!(hit["snippet"].as_str().unwrap().contains("Rust 編譯錯誤"));
        assert_eq!(
            native_editor_search("İSTANBUL", false, "i\u{307}stanbul").unwrap()["found"],
            true
        );
        assert_eq!(
            native_editor_search("abc", false, "xyz").unwrap()["found"],
            false
        );
    }
}
