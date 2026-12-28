//! Bounded read-only restored Claude/Codex conversation reader.
//! The Host chooses a verified provider file; never merge this text into PTY.
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const PAGE_BYTES: u64 = 1024 * 1024;
const READ_BLOCK_BYTES: usize = 16 * 1024;
pub(super) const MAX_LINE_BYTES: usize = 128 * 1024;
const MAX_TEXT_CHARS: usize = 8000;
pub(super) const MAX_MESSAGES: usize = 60;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Message {
    pub role: &'static str,
    pub text: String,
    pub timestamp: Option<String>,
}

impl Message {
    /// When it was said, if the Agent wrote that down.
    pub(super) fn said_at(&self) -> Option<DateTime<Utc>> {
        let time = DateTime::parse_from_rfc3339(self.timestamp.as_deref()?).ok()?;
        Some(time.with_timezone(&Utc))
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Page {
    pub messages: Vec<Message>,
    pub has_more: bool,
    pub next_before: Option<u64>,
    pub source: &'static str,
    pub read_only: bool,
}

fn visible_text(content: &Value) -> Option<String> {
    let text = if let Some(s) = content.as_str() {
        s.to_owned()
    } else {
        let texts: Vec<_> = content
            .as_array()?
            .iter()
            .filter(|v| matches!(v["type"].as_str(), Some("text" | "output_text")))
            .filter_map(|v| v["text"].as_str())
            .collect();
        if texts.is_empty() {
            return None;
        }
        texts.join("\n")
    };
    let text = text.trim();
    if text.is_empty() {
        None
    } else {
        Some(text.chars().take(MAX_TEXT_CHARS).collect())
    }
}

/// Never include tool inputs/results, hidden thinking, reasoning or sidechains.
pub(super) fn parse_message(provider: &str, line: &str, native: &str) -> Option<Message> {
    if line.len() > MAX_LINE_BYTES {
        return None;
    }
    let event: Value = serde_json::from_str(line).ok()?;
    let (role, text) = match provider {
        "claude" => {
            if event["sessionId"] != native
                || event["isSidechain"] == true
                || event["isMeta"] == true
            {
                return None;
            }
            let role = match (event["type"].as_str()?, event["message"]["role"].as_str()?) {
                ("user", "user") => "user",
                ("assistant", "assistant") => "assistant",
                _ => return None,
            };
            (role, visible_text(&event["message"]["content"])?)
        }
        "codex" => {
            if event["type"] != "event_msg" {
                return None;
            }
            match event.pointer("/payload/type")?.as_str()? {
                "user_message" => ("user", visible_text(event.pointer("/payload/message")?)?),
                "agent_message" => (
                    "assistant",
                    visible_text(event.pointer("/payload/message")?)?,
                ),
                _ => return None,
            }
        }
        _ => return None,
    };
    Some(Message {
        role,
        text,
        timestamp: event["timestamp"].as_str().map(str::to_owned),
    })
}

/// Accumulates newest-first while retaining at most the requested page.
/// A normal page looks for one additional visible record to keep the existing
/// pagination cursor semantics. A completed-turn report needs no lookahead.
struct ReversePage {
    messages: Vec<Message>,
    oldest_offset: u64,
    limit: usize,
    lookahead: bool,
}

impl ReversePage {
    fn new(limit: usize, lookahead: bool) -> Self {
        Self {
            messages: Vec::with_capacity(limit),
            oldest_offset: 0,
            limit,
            lookahead,
        }
    }

    fn accept(&mut self, provider: &str, native: &str, offset: u64, bytes: &[u8]) -> bool {
        let Some(message) = std::str::from_utf8(bytes)
            .ok()
            .and_then(|line| parse_message(provider, line.trim(), native))
        else {
            return false;
        };
        if self.messages.len() == self.limit {
            return true;
        }
        self.oldest_offset = offset;
        self.messages.push(message);
        !self.lookahead && self.messages.len() == self.limit
    }

    fn finish(mut self, next_before: Option<u64>) -> Page {
        self.messages.reverse();
        let next_before = next_before.filter(|offset| *offset > 0);
        Page {
            messages: self.messages,
            has_more: next_before.is_some(),
            next_before,
            source: "nativeProvider",
            read_only: true,
        }
    }

    fn finish_early(self) -> Page {
        let next = self.lookahead.then_some(self.oldest_offset);
        self.finish(next)
    }
}

fn open_page(
    path: &Path,
    provider: &str,
    before: Option<u64>,
    limit: usize,
) -> std::io::Result<(File, u64)> {
    if !matches!(provider, "claude" | "codex") || !(1..=MAX_MESSAGES).contains(&limit) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Invalid conversation limit",
        ));
    }
    let file = File::open(path)?;
    let file_len = file.metadata()?.len();
    let end = before.unwrap_or(file_len);
    if end > file_len {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Stale history cursor",
        ));
    }
    Ok((file, end))
}

/// Read backward in small blocks, stopping once the visible page is known.
/// Preserve the original 1 MiB slice boundary, line-size limit (including
/// the newline), and cursor rules. Only cross-block lines need scratch bytes,
/// and an oversized line is skipped without accumulating its whole payload.
fn read_page_range(
    file: &mut (impl Read + Seek),
    provider: &str,
    native: &str,
    end: u64,
    limit: usize,
    lookahead: bool,
) -> std::io::Result<Page> {
    let start = end.saturating_sub(PAGE_BYTES);
    let mut page = ReversePage::new(limit, lookahead);
    let mut cursor = end;
    let mut line_end = end;
    let mut block = [0u8; READ_BLOCK_BYTES];
    let mut tail = Vec::new();

    while cursor > start {
        let block_start = cursor.saturating_sub(READ_BLOCK_BYTES as u64).max(start);
        let len = (cursor - block_start) as usize;
        file.seek(SeekFrom::Start(block_start))?;
        file.read_exact(&mut block[..len])?;

        // A line ending in LF includes it in the size bound, but that LF
        // is not another line. The same applies to the last line of a page.
        let mut upper = len;
        if cursor == line_end && block[upper - 1] == b'\n' {
            upper -= 1;
        }
        while let Some(newline) = block[..upper].iter().rposition(|byte| *byte == b'\n') {
            let offset = block_start + newline as u64 + 1;
            if line_end - offset <= MAX_LINE_BYTES as u64 {
                let part = &block[newline + 1..upper];
                let bytes = if tail.is_empty() {
                    part
                } else {
                    tail.extend(part.iter().rev());
                    tail.reverse();
                    tail.as_slice()
                };
                if page.accept(provider, native, offset, bytes) {
                    return Ok(page.finish_early());
                }
            }
            tail.clear();
            line_end = offset;
            upper = newline;
        }

        // Preserve only the unfinished suffix of a line that can still fit.
        // Store it reversed so stitching older blocks is linear, not a
        // repeated prepend/copy of a growing JSON record.
        if line_end - block_start <= MAX_LINE_BYTES as u64 {
            tail.extend(block[..upper].iter().rev());
        } else {
            tail.clear();
        }
        cursor = block_start;
    }

    if start == 0 && line_end <= MAX_LINE_BYTES as u64 {
        // The first line of a file has no preceding LF.
        tail.reverse();
        if page.accept(provider, native, 0, &tail) {
            return Ok(page.finish_early());
        }
    }

    let next = (start > 0).then_some(if line_end == end {
        // No complete line before the trailing fragment/oversized line.
        start
    } else {
        // Like the forward reader, discard the first possibly partial line
        // at a nonzero slice boundary and resume immediately after its LF.
        line_end
    });
    Ok(page.finish(next))
}

/// Paginate backward using file byte offsets, at most 1 MiB per slice.
/// The caller cannot pass file paths and never learns the provider config root.
#[cfg(test)]
fn read_page(
    path: &Path,
    provider: &str,
    native: &str,
    before: Option<u64>,
    limit: usize,
) -> std::io::Result<Page> {
    let (mut file, end) = open_page(path, provider, before, limit)?;
    read_page_range(&mut file, provider, native, end, limit, true)
}

fn read_visible_range(
    file: &mut (impl Read + Seek),
    provider: &str,
    native: &str,
    end: u64,
    limit: usize,
    lookahead: bool,
) -> std::io::Result<Page> {
    let mut page = read_page_range(file, provider, native, end, limit, lookahead)?;
    for _ in 1..4 {
        if !page.messages.is_empty() || !page.has_more {
            break;
        }
        let Some(cursor) = page.next_before else {
            break;
        };
        page = read_page_range(file, provider, native, cursor, limit, lookahead)?;
    }
    Ok(page)
}

/// A native Agent may append several MiB of tool results after its final
/// human-visible turn. Skip at most four bounded empty slices on a single
/// read, so opening a restored Tab shows real dialogue instead of an empty
/// panel. This remains read-only, with a hard 4 MiB I/O budget and one open
/// file handle across all slices.
pub(super) fn read_visible_page(
    path: &Path,
    provider: &str,
    native: &str,
    before: Option<u64>,
    limit: usize,
) -> std::io::Result<Page> {
    let (mut file, end) = open_page(path, provider, before, limit)?;
    read_visible_range(&mut file, provider, native, end, limit, true)
}

/// Completed-turn reports only need the newest visible record, including
/// a user record if it is newer than every assistant response.
pub(super) fn read_latest_visible_message(
    path: &Path,
    provider: &str,
    native: &str,
) -> std::io::Result<Option<Message>> {
    let (mut file, end) = open_page(path, provider, None, 1)?;
    Ok(
        read_visible_range(&mut file, provider, native, end, 1, false)?
            .messages
            .pop(),
    )
}

/// How a conversation began, or None when it does not begin with the user, was
/// cut short, or is not found near the start of the file.
pub(super) fn read_first_visible_message(
    path: &Path,
    provider: &str,
    native: &str,
) -> std::io::Result<Option<Message>> {
    let (file, _) = open_page(path, provider, None, 1)?;
    let mut reader = std::io::BufReader::new(file.take(PAGE_BYTES));
    let mut line = Vec::new();
    while std::io::BufRead::read_until(&mut reader, b'\n', &mut line)? > 0 {
        let message = std::str::from_utf8(&line)
            .ok()
            .and_then(|line| parse_message(provider, line.trim(), native));
        if let Some(message) = message {
            let whole = message.text.chars().count() < MAX_TEXT_CHARS;
            return Ok(Some(message).filter(|message| message.role == "user" && whole));
        }
        line.clear();
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Cursor;

    // Reference the previous forward-scan algorithm to verify cursor and
    // visibility parity, including nonzero boundaries inside a JSONL line.
    fn forward_reference(
        bytes: &[u8],
        provider: &str,
        native: &str,
        end: u64,
        limit: usize,
    ) -> Page {
        let start = end.saturating_sub(PAGE_BYTES);
        let slice = &bytes[start as usize..end as usize];
        let skipped = if start > 0 {
            slice
                .iter()
                .position(|v| *v == b'\n')
                .map_or(slice.len(), |i| i + 1)
        } else {
            0
        };
        let mut events = Vec::new();
        let mut pos = skipped;
        while pos < slice.len() {
            let line_end = slice[pos..]
                .iter()
                .position(|v| *v == b'\n')
                .map_or(slice.len(), |offset| pos + offset + 1);
            if line_end - pos <= MAX_LINE_BYTES {
                if let Ok(line) = std::str::from_utf8(&slice[pos..line_end]) {
                    if let Some(message) = parse_message(provider, line.trim(), native) {
                        events.push((start + pos as u64, message));
                    }
                }
            }
            pos = line_end;
        }
        let first = events.len().saturating_sub(limit);
        let next = if first > 0 {
            Some(events[first].0)
        } else if start > 0 {
            Some(if skipped == slice.len() {
                start
            } else {
                start + skipped as u64
            })
        } else {
            None
        };
        Page {
            messages: events.into_iter().skip(first).map(|(_, m)| m).collect(),
            has_more: next.is_some_and(|offset| offset > 0),
            next_before: next.filter(|offset| *offset > 0),
            source: "nativeProvider",
            read_only: true,
        }
    }

    struct CountedReader<'a> {
        cursor: Cursor<&'a [u8]>,
        bytes_read: usize,
    }

    impl<'a> CountedReader<'a> {
        fn new(bytes: &'a [u8]) -> Self {
            Self {
                cursor: Cursor::new(bytes),
                bytes_read: 0,
            }
        }
    }

    impl Read for CountedReader<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let read = self.cursor.read(buf)?;
            self.bytes_read += read;
            Ok(read)
        }
    }

    impl Seek for CountedReader<'_> {
        fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
            self.cursor.seek(pos)
        }
    }

    fn codex_message(role: &str, message: &str) -> String {
        json!({"type":"event_msg","payload":{"type":role,"message":message}}).to_string()
    }

    #[test]
    fn newest_visible_message_reads_only_one_block() {
        let mut text = "x".repeat(PAGE_BYTES as usize * 2);
        text.push('\n');
        text.push_str(&codex_message("user_message", "newest question"));
        text.push('\n');
        text.push_str(&codex_message("agent_message", "最新回答 😀"));
        text.push('\n');

        let mut reader = CountedReader::new(text.as_bytes());
        let page = read_visible_range(&mut reader, "codex", "native", text.len() as u64, 1, false)
            .unwrap();
        assert_eq!(page.messages[0].text, "最新回答 😀");
        assert_eq!(reader.bytes_read, READ_BLOCK_BYTES);
        assert_eq!(
            page.messages,
            forward_reference(text.as_bytes(), "codex", "native", text.len() as u64, 1).messages
        );
        // A newer user message must stop report recovery before any stale
        // assistant response, even without a trailing newline.
        text.push_str(&codex_message("user_message", "new unresolved question"));
        let mut reader = CountedReader::new(text.as_bytes());
        let page = read_visible_range(&mut reader, "codex", "native", text.len() as u64, 1, false)
            .unwrap();
        assert_eq!(page.messages[0].role, "user");
        assert_eq!(reader.bytes_read, READ_BLOCK_BYTES);
    }

    #[test]
    fn reverse_pages_match_previous_forward_reader_at_every_tested_boundary() {
        let mut bytes = Vec::new();
        let first = codex_message("user_message", "before giant payload");
        bytes.extend_from_slice(first.as_bytes());
        bytes.push(b'\n');
        bytes.extend(std::iter::repeat_n(b'x', PAGE_BYTES as usize + 123));
        bytes.push(b'\n');
        for n in 0..70 {
            if n % 4 == 0 {
                bytes.extend_from_slice(b"\n\xffinvalid utf8\r\n");
            }
            if n % 7 == 0 {
                // An ignored record longer than the permitted line length.
                bytes.extend_from_slice(
                    codex_message("reasoning", &"x".repeat(MAX_LINE_BYTES)).as_bytes(),
                );
                bytes.push(b'\n');
            }
            let text = if n % 3 == 0 {
                format!("unicode {n}:{}", "界😀e\u{301}".repeat(2300))
            } else {
                format!("answer {n}")
            };
            bytes.extend_from_slice(
                codex_message(
                    if n % 2 == 0 {
                        "user_message"
                    } else {
                        "agent_message"
                    },
                    &text,
                )
                .as_bytes(),
            );
            if n < 69 {
                bytes.extend_from_slice(b"\r\n");
            }
        }

        let mut ends = vec![
            0,
            1,
            first.len() as u64,
            first.len() as u64 + 1,
            READ_BLOCK_BYTES as u64,
            PAGE_BYTES - 1,
            PAGE_BYTES,
            PAGE_BYTES + 1,
            PAGE_BYTES + first.len() as u64 + 1,
            bytes.len() as u64,
        ];
        for distance in [
            1,
            2,
            3,
            15,
            64,
            READ_BLOCK_BYTES - 1,
            READ_BLOCK_BYTES,
            READ_BLOCK_BYTES + 1,
            MAX_LINE_BYTES,
            PAGE_BYTES as usize,
        ] {
            ends.push((bytes.len() - distance) as u64);
        }
        for end in ends {
            for limit in [1, 2, 5, 30, MAX_MESSAGES] {
                let expected = forward_reference(&bytes, "codex", "native", end, limit);
                let mut reader = CountedReader::new(&bytes);
                let actual =
                    read_page_range(&mut reader, "codex", "native", end, limit, true).unwrap();
                assert_eq!(
                    actual.messages, expected.messages,
                    "end={end}, limit={limit}"
                );
                assert_eq!(
                    actual.next_before, expected.next_before,
                    "end={end}, limit={limit}"
                );
                assert_eq!(actual.has_more, expected.has_more);
                assert!(reader.bytes_read <= PAGE_BYTES as usize);
            }
        }
    }

    #[test]
    fn split_unicode_lines_and_exact_size_limits_are_preserved() {
        let prefix = codex_message("agent_message", "");
        let padding = MAX_LINE_BYTES - prefix.len() - 1;
        let exact = codex_message("agent_message", &"a".repeat(padding));
        assert_eq!(exact.len() + 1, MAX_LINE_BYTES);
        let oversized = codex_message("agent_message", &"a".repeat(padding + 1));
        let unicode = codex_message("user_message", &"界😀e\u{301}".repeat(3500));
        let text = format!("{unicode}\r\n{exact}\n{oversized}\n");
        let mut reader = CountedReader::new(text.as_bytes());
        let page =
            read_page_range(&mut reader, "codex", "native", text.len() as u64, 5, true).unwrap();
        assert_eq!(page.messages.len(), 2);
        assert_eq!(page.messages[0].role, "user");
        assert!(page.messages[0].text.starts_with("界😀e\u{301}"));
        assert_eq!(page.messages[1].text.len(), MAX_TEXT_CHARS);
        assert_eq!(
            page.messages,
            forward_reference(text.as_bytes(), "codex", "native", text.len() as u64, 5).messages
        );
        assert!(!page.has_more);
    }

    #[test]
    fn latest_visible_search_stops_at_the_existing_four_slice_budget() {
        let earlier = codex_message("agent_message", "older visible answer");
        let text = format!("{earlier}\n{}\n", "x".repeat(PAGE_BYTES as usize * 5));
        let mut reader = CountedReader::new(text.as_bytes());
        let page = read_visible_range(&mut reader, "codex", "native", text.len() as u64, 1, false)
            .unwrap();
        assert!(page.messages.is_empty());
        assert!(page.has_more);
        assert_eq!(reader.bytes_read, PAGE_BYTES as usize * 4);
    }

    #[test]
    fn restored_tab_skips_bounded_empty_tool_slices_to_find_prior_dialogue() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("original.jsonl");
        let id = "550e8400-e29b-41d4-a716-446655440065";
        let user = json!({"type":"user","sessionId":id,
            "message":{"role":"user","content":"原本的問題"}})
        .to_string();
        let assistant = json!({"type":"assistant","sessionId":id,
            "message":{"role":"assistant","content":"原本的回答"}})
        .to_string();
        let tool = json!({"type":"user","sessionId":id,
            "message":{"role":"user","content":[{"type":"tool_result","content":"ignored"}]}})
        .to_string();
        let mut output = format!("{user}\n{assistant}\n");
        for _ in 0..12_000 {
            output.push_str(&tool);
            output.push('\n');
        }
        assert!(output.len() > 1024 * 1024);
        std::fs::write(&path, output).unwrap();
        let page = read_visible_page(&path, "claude", id, None, 30).unwrap();
        assert_eq!(page.messages.len(), 2);
        assert_eq!(page.messages[0].text, "原本的問題");
        assert_eq!(page.messages[1].text, "原本的回答");
    }

    #[test]
    fn claude_rejects_tool_sidechain_and_foreign_session() {
        let id = "550e8400-e29b-41d4-a716-446655440001";
        let assistant = json!({"type":"assistant","sessionId":id,
            "message":{"role":"assistant","content":[
                {"type":"text","text":"assistant reply"},
                {"type":"tool_use","input":{"command":"PRIVATE"}}]}});
        assert_eq!(
            parse_message("claude", &assistant.to_string(), id)
                .unwrap()
                .text,
            "assistant reply"
        );
        for bad in [
            json!({"type":"user","sessionId":id,"message":{"role":"user","content":[{"type":"tool_result","content":"SECRET"}]}}),
            json!({"type":"user","sessionId":id,"isSidechain":true,"message":{"role":"user","content":"HIDDEN"}}),
            json!({"type":"assistant","sessionId":"foreign","message":{"role":"assistant","content":"WRONG"}}),
        ] {
            assert!(parse_message("claude", &bad.to_string(), id).is_none());
        }
    }

    #[test]
    fn codex_only_user_and_agent_messages() {
        let id = "550e8400-e29b-41d4-a716-446655440001";
        let good =
            json!({"type":"event_msg","payload":{"type":"agent_message","message":"response"}});
        assert_eq!(
            parse_message("codex", &good.to_string(), id).unwrap().role,
            "assistant"
        );
        for typ in ["reasoning", "tool_result", "exec_command_begin"] {
            assert!(parse_message(
                "codex",
                &json!({"type":"event_msg",
                "payload":{"type":typ,"message":"INTERNAL"}})
                .to_string(),
                id
            )
            .is_none());
        }
        assert!(parse_message(
            "codex",
            &json!({"type":"response_item",
            "payload":{"type":"message","content":"duplicate"}})
            .to_string(),
            id
        )
        .is_none());
    }

    #[test]
    fn giant_tool_line_cannot_trap_reverse_page_cursor() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("verified.jsonl");
        let first =
            json!({"type":"event_msg","payload":{"type":"user_message","message":"earliest"}})
                .to_string();
        let huge = "x".repeat(PAGE_BYTES as usize + 128);
        std::fs::write(&path, format!("{first}\n{huge}\n")).unwrap();
        let page = read_page(&path, "codex", "native", None, 30).unwrap();
        assert!(page.messages.is_empty());
        let next = page.next_before.unwrap();
        assert!(next < std::fs::metadata(&path).unwrap().len());
        let older = read_page(&path, "codex", "native", Some(next), 30).unwrap();
        assert!(
            older
                .messages
                .iter()
                .any(|message| message.text == "earliest")
                || older.has_more
        );
    }

    #[test]
    fn pages_read_backward_without_duplicates_or_tool_leakage() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("verified.jsonl");
        let mut lines = Vec::new();
        for n in 0..13 {
            lines.push(json!({"type":"event_msg","payload":{"type":"user_message","message":format!("q{n}")}}).to_string());
            lines.push(
                json!({"type":"event_msg","payload":{"type":"reasoning","message":"INTERNAL"}})
                    .to_string(),
            );
        }
        std::fs::write(&f, format!("{}\n", lines.join("\n"))).unwrap();
        let mut next = None;
        let mut seen = Vec::new();
        loop {
            let page = read_page(&f, "codex", "native", next, 5).unwrap();
            // The UI prepends each older page above newer history.
            seen.splice(0..0, page.messages.iter().map(|m| m.text.clone()));
            if !page.has_more {
                break;
            }
            let cursor = page.next_before.unwrap();
            assert!(next.is_none_or(|previous| cursor < previous));
            next = Some(cursor);
        }
        assert_eq!(seen.len(), 13);
        assert_eq!(seen.first().map(String::as_str), Some("q0"));
        assert_eq!(seen.last().map(String::as_str), Some("q12"));
        assert_eq!(
            seen.len(),
            (0..13).collect::<std::collections::HashSet<_>>().len()
        );
        assert!(read_page(&f, "codex", "native", Some(u64::MAX), 5).is_err());
        assert!(read_page(&f, "codex", "native", None, 61).is_err());
    }
}
