//! Window-bound identities and bounded read-only inspection of Native editor buffers.
use serde_json::{json, Value};

pub const NATIVE_EDITOR_PREFIX: &str = "gpui-editor:";
pub const MAX_NATIVE_EDITOR_TABS: usize = 88;
pub const NATIVE_DIFF_PREFIX: &str = "gpui-diff:";
pub const NATIVE_RANGE_PREFIX: &str = "gpui-range:";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeContentKind {
    Editor,
    FileDiff,
    BranchDiff,
}

impl NativeContentKind {
    pub fn from_catalog(value: &Value) -> Option<Self> {
        match value.get("kind") {
            None => Some(Self::Editor),
            Some(value) => match value.as_str()? {
                "gitFileCompare" => Some(Self::FileDiff),
                "gitBranchCompare" => Some(Self::BranchDiff),
                _ => None,
            },
        }
    }
    pub fn catalog_kind(self) -> &'static str {
        match self {
            Self::Editor => "editor",
            Self::FileDiff => "gitFileCompare",
            Self::BranchDiff => "gitBranchCompare",
        }
    }
    pub fn tab_kind(self) -> &'static str {
        if self == Self::Editor {
            "editor"
        } else {
            "gitDiff"
        }
    }
    fn prefix(self) -> &'static str {
        match self {
            Self::Editor => NATIVE_EDITOR_PREFIX,
            Self::FileDiff => NATIVE_DIFF_PREFIX,
            Self::BranchDiff => NATIVE_RANGE_PREFIX,
        }
    }
}

pub fn is_native_content_id(id: &str) -> bool {
    [
        NATIVE_EDITOR_PREFIX,
        NATIVE_DIFF_PREFIX,
        NATIVE_RANGE_PREFIX,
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
    for ch in text.chars().filter(|ch| !ch.is_control()) {
        if title.len() + ch.len_utf8() > 64 {
            break;
        }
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
    if items.len() > MAX_NATIVE_EDITOR_TABS {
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
