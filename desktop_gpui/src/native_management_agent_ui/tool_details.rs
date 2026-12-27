//! What a tool was given and gave back, read from the Host when a call opens.
use super::{
    management_center::{ManagementFileChange, ManagementToolCall},
    tool_sentences::tool_unfinished,
    turn_changes::ChangedFile,
    *,
};
use std::sync::Arc;

const MAX_KEPT: usize = 48;
/// A long text is laid out as a whole, so a chat shows only its beginning.
const MAX_SHOWN: usize = 32 * 1024;
const MAX_PATCH_LINES: usize = 400;
const REFRESH: Duration = Duration::from_millis(900);

pub(super) const ADDED: u32 = 0x7fc98f;
pub(super) const REMOVED: u32 = 0xe38383;

#[derive(Debug, Default, PartialEq)]
pub(super) struct ToolDetail {
    input: String,
    output: String,
    truncated: bool,
    diffs: Vec<FileDiff>,
}

#[derive(Debug, PartialEq)]
struct FileDiff {
    change: ManagementFileChange,
    patch: String,
}

impl ToolDetail {
    /// The difference of one file.
    pub(super) fn from_diff(change: ManagementFileChange, reply: &Value) -> Self {
        let patch = field(reply, "diff");
        Self {
            truncated: reply["truncated"] == true || patch.lines().count() > MAX_PATCH_LINES,
            diffs: vec![FileDiff { change, patch }],
            ..Default::default()
        }
    }

    pub(super) fn from_reply(reply: &Value) -> Self {
        let detail = &reply["detail"];
        let text = |key: &str| match &detail[key] {
            Value::Null => String::new(),
            Value::String(text) => text.trim_end().to_owned(),
            other => serde_json::to_string_pretty(other).unwrap_or_default(),
        };
        Self {
            input: text("input"),
            output: text("output"),
            truncated: detail["truncated"] == true,
            diffs: detail["diffs"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|file| FileDiff {
                    change: ManagementFileChange {
                        path: field(file, "path"),
                        added: file["added"].as_u64().unwrap_or(0),
                        removed: file["removed"].as_u64().unwrap_or(0),
                    },
                    patch: field(file, "patch"),
                })
                .collect(),
        }
    }
}

struct Known {
    detail: Option<Arc<ToolDetail>>,
    /// The call was over when this was read, so it cannot change any more.
    complete: bool,
    failed: bool,
    at: Instant,
    revision: u64,
}

#[derive(Default)]
pub(super) struct ToolDetails {
    calls: HashMap<String, Known>,
    revision: u64,
}

impl ToolDetails {
    /// Whether an open call has to be read, now that it is `running` or not.
    fn due(&self, key: &str, running: bool) -> bool {
        match self.calls.get(key) {
            None => true,
            Some(known) if known.complete => false,
            Some(known) if known.failed || running => known.at.elapsed() >= REFRESH,
            Some(_) => true,
        }
    }
    pub(super) fn store(
        &mut self,
        key: String,
        detail: Option<ToolDetail>,
        running: bool,
        open: &dyn Fn(&str) -> bool,
    ) -> bool {
        if self.calls.len() >= MAX_KEPT {
            self.calls.retain(|key, _| open(key));
        }
        let old = self.calls.remove(&key);
        let failed = detail.is_none();
        let previous = old.as_ref().and_then(|known| known.detail.clone());
        let shown = detail.map(Arc::new).or_else(|| previous.clone());
        let changed = old.as_ref().is_none_or(|known| known.failed != failed) || shown != previous;
        if changed {
            self.revision += 1;
        }
        self.calls.insert(
            key,
            Known {
                detail: shown,
                complete: !failed && !running,
                failed,
                at: Instant::now(),
                revision: if changed {
                    self.revision
                } else {
                    old.map_or(self.revision, |known| known.revision)
                },
            },
        );
        changed
    }
    /// Changes with what is shown for a call.
    pub fn revision(&self, key: &str) -> u64 {
        self.calls.get(key).map_or(0, |known| known.revision)
    }
}

fn shortened(text: &str, limit: usize) -> &str {
    let mut end = limit.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Unified patch lines with their color. File headers repeat the card title.
fn patch_lines(patch: &str) -> impl Iterator<Item = (&str, u32)> {
    let mut inside = false;
    patch.lines().filter_map(move |line| {
        if line.starts_with("@@") {
            inside = true;
            return Some((line, MUTED));
        }
        if !inside && (line.starts_with("--- ") || line.starts_with("+++ ")) {
            return None;
        }
        Some((
            line,
            match line.as_bytes().first() {
                Some(b'+') => ADDED,
                Some(b'-') => REMOVED,
                _ => TEXT,
            },
        ))
    })
}

pub(super) fn change_notes(files: &[ManagementFileChange]) -> Vec<(String, u32)> {
    let added: u64 = files.iter().map(|file| file.added).sum();
    let removed: u64 = files.iter().map(|file| file.removed).sum();
    if files.is_empty() {
        return Vec::new();
    }
    vec![
        (format!("+{added}"), ADDED),
        (format!("−{removed}"), REMOVED),
    ]
}

impl NativeManagementPanel {
    /// Reads one open call at a time. Running calls are read again.
    pub(super) fn load_tool_details(&mut self, cx: &mut Context<Self>) {
        if self.detail_loading || !self.open || self.mode != Mode::Chat || !self.chat_features() {
            return;
        }
        let live = self.turn_live();
        let Some(chat) = self.selected.clone() else {
            return;
        };
        let Some(local) = self.local.get(&chat) else {
            return;
        };
        if local.expanded_tools.is_empty() && local.chat.open_changes.is_empty() {
            return;
        }
        let next = self.messages.iter().rev().find_map(|message| {
            let tool = message.tool.as_ref()?;
            if !local.shows_details(&tool.key) {
                return None;
            }
            let running = live && tool_unfinished(tool);
            let due = local.chat.details.due(&tool.key, running);
            let (generation, _) = tool.key.split_once(':')?;
            (due).then(|| {
                (
                    tool.key.clone(),
                    generation.to_owned(),
                    tool.id.clone(),
                    running,
                )
            })
        });
        let Some((key, generation, Some(call), running)) = next else {
            return;
        };
        self.detail_loading = true;
        let relay = self.relay.clone();
        let payload = json!({"managementSessionId":chat,"generation":generation,"toolCallId":call});
        cx.spawn(async move |owner, cx| {
            let result = cx
                .background_spawn(async move {
                    let reply = relay.request("toolDetail", payload)?;
                    Ok::<_, std::io::Error>(ToolDetail::from_reply(&reply))
                })
                .await;
            let _ = owner.update(cx, |panel, cx| {
                panel.detail_loading = false;
                let failed = result.is_err();
                if let Some(local) = panel.local.get_mut(&chat) {
                    let mut details = std::mem::take(&mut local.chat.details);
                    let changed = details.store(key.clone(), result.ok(), running, &|known| {
                        local.shows_details(known)
                    });
                    local.chat.details = details;
                    if changed {
                        local.dirty_tool(&key);
                        cx.notify();
                    }
                }
                if !failed {
                    panel.load_tool_details(cx);
                }
            });
        })
        .detach();
    }

    fn text_block(
        &self,
        key: &str,
        title: &str,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        if text.is_empty() {
            return None;
        }
        let copy = text.to_owned();
        Some(
            div()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_color(rgb(MUTED))
                        .child(chat_text(self.locale, title))
                        .child(
                            icon_button(
                                gpui::SharedString::from(format!("{key}-{title}-copy")),
                                UiIcon::Copy,
                                chat_text(self.locale, "Copy"),
                                false,
                            )
                            .h(px(22.))
                            .w(px(22.))
                            .on_click(cx.listener(
                                move |_, _, _, cx| {
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                        copy.clone(),
                                    ));
                                },
                            )),
                        ),
                )
                .child(
                    div()
                        .id(gpui::SharedString::from(format!("{key}-{title}")))
                        .max_h(px(220.))
                        .overflow_y_scroll()
                        .rounded_md()
                        .bg(rgb(TOOLBAR))
                        .p_2()
                        .font_family("JetBrains Mono")
                        .child(shortened(text, MAX_SHOWN).to_owned()),
                ),
        )
    }

    fn diff_card(&self, key: &str, index: usize, file: &FileDiff) -> gpui::Div {
        let path = file.change.path.clone();
        let name = path
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or_default()
            .to_owned();
        let notes = change_notes(std::slice::from_ref(&file.change));
        let lines = patch_lines(&file.patch)
            .take(MAX_PATCH_LINES)
            .map(|(line, color)| {
                let shade = match color {
                    ADDED => Some(0x7fc98f1c),
                    REMOVED => Some(0xe383831c),
                    _ => None,
                };
                div()
                    .px_2()
                    .min_h(px(17.))
                    .whitespace_nowrap()
                    .text_color(rgb(color))
                    .when_some(shade, |row, shade| row.bg(gpui::rgba(shade)))
                    .child(line.to_owned())
            })
            .collect::<Vec<_>>();
        div()
            .min_w_0()
            .rounded_md()
            .border_1()
            .border_color(rgb(BORDER_ACTIVE))
            .overflow_hidden()
            .child(
                div()
                    .id(gpui::SharedString::from(format!("{key}-file-{index}")))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .bg(rgb(ELEVATED))
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(path.clone()).build(window, cx)
                    })
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .children(
                        notes
                            .into_iter()
                            .map(|(note, color)| div().text_color(rgb(color)).child(note)),
                    ),
            )
            .when(!lines.is_empty(), |card| {
                card.child(
                    div()
                        .id(gpui::SharedString::from(format!("{key}-patch-{index}")))
                        .max_h(px(280.))
                        .overflow_scroll()
                        .bg(rgb(TOOLBAR))
                        .py_1()
                        .font_family("JetBrains Mono")
                        .children(lines),
                )
            })
    }

    /// What a work did to one file, or none while it is read.
    pub(super) fn read_diff(
        &self,
        key: &str,
        detail: Option<&Result<ToolDetail, ()>>,
    ) -> gpui::Div {
        let body = div().min_w_0().py_1().flex().flex_col().gap_2().text_xs();
        let note = |text: String| div().text_color(rgb(MUTED)).child(text);
        match detail {
            None => body.child(note(chat_text(self.locale, "Loading details…"))),
            Some(Err(())) => body.child(note(self.t("The difference could not be loaded."))),
            Some(Ok(detail)) => {
                let diffs = detail.diffs.iter().enumerate();
                body.children(diffs.map(|(index, diff)| self.diff_card(key, index, diff)))
                    .when(detail.truncated, |body| {
                        body.child(note(self.t("The rest is too long to show.")))
                    })
            }
        }
    }

    /// The diffs of the calls that changed one file.
    pub(super) fn file_diffs(&self, local: &LocalSession, file: &ChangedFile) -> gpui::Div {
        let body = div().min_w_0().py_1().flex().flex_col().gap_2().text_xs();
        let known = |key: &String| local.chat.details.calls.get(key);
        let mut cards = Vec::new();
        for key in &file.calls {
            let Some(detail) = known(key).and_then(|known| known.detail.as_ref()) else {
                continue;
            };
            let id = format!("management-change-{key}");
            let diffs = detail.diffs.iter().enumerate();
            cards.extend(
                diffs
                    .filter(|(_, diff)| diff.change.path == file.path)
                    .map(|(index, diff)| self.diff_card(&id, index, diff)),
            );
        }
        let source = if file.calls.iter().any(|key| known(key).is_none()) {
            "Loading details…"
        } else if file
            .calls
            .iter()
            .any(|key| known(key).is_some_and(|known| known.failed))
        {
            "The details could not be loaded."
        } else {
            "The Agent reported no details."
        };
        if cards.is_empty() {
            cards.push(
                div()
                    .text_color(rgb(MUTED))
                    .child(chat_text(self.locale, source)),
            );
        }
        body.children(cards)
    }

    pub(super) fn reported_details(
        &self,
        local: &LocalSession,
        tool: &ManagementToolCall,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let body = div().py_1().min_w_0().flex().flex_col().gap_2().text_xs();
        let note = |source: &str| {
            div()
                .text_color(rgb(MUTED))
                .child(chat_text(self.locale, source))
        };
        let known = local.chat.details.calls.get(&tool.key);
        let Some(detail) = known.and_then(|known| known.detail.clone()) else {
            return body.child(note(match known {
                _ if tool.id.is_none() => "The Agent reported no details.",
                Some(_) => "The details could not be loaded.",
                None => "Loading details…",
            }));
        };
        if *detail == ToolDetail::default() {
            return body.child(note("The Agent reported no details."));
        }
        let key = format!("management-detail-{}", tool.key);
        let shortened = detail.truncated
            || detail.input.len() > MAX_SHOWN
            || detail.output.len() > MAX_SHOWN
            || detail
                .diffs
                .iter()
                .any(|file| file.patch.lines().count() > MAX_PATCH_LINES);
        body.children(self.text_block(&key, "Input", &detail.input, cx))
            .children(
                detail
                    .diffs
                    .iter()
                    .enumerate()
                    .map(|(index, file)| self.diff_card(&key, index, file)),
            )
            .children(self.text_block(&key, "Output", &detail.output, cx))
            .when(shortened, |body| {
                body.child(note("Only a part of the details is shown."))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn management_bot_chat_details_are_read_again_only_while_running() {
        let reply = json!({"detail":{"input":{"path":"a.rs"},"output":"done\n","truncated":true,
            "diffs":[{"path":"src/a.rs","added":1,"removed":1,"patch":"--- a\n+++ b\n@@ -1 +1 @@\n-old\n+new"}]}});
        let detail = || Some(ToolDetail::from_reply(&reply));
        let found = detail().unwrap();
        assert!(found.input.contains("\"path\""));
        assert_eq!((found.output.as_str(), found.truncated), ("done", true));
        assert_eq!(
            ToolDetail::from_reply(&json!({"detail":null})),
            ToolDetail::default()
        );
        let mut details = ToolDetails::default();
        let open = |_: &str| true;
        assert!(details.due("a", true));
        assert!(details.store("a".into(), detail(), true, &open));
        let first = details.revision("a");
        assert!(!details.due("a", true), "not at every poll");
        assert!(details.due("a", false), "once more at its end");
        assert!(!details.store("a".into(), detail(), false, &open));
        assert_eq!(
            details.revision("a"),
            first,
            "same content keeps its layout"
        );
        assert!(!details.due("a", false));
        // A failure keeps what is shown and is tried again later.
        assert!(details.store("b".into(), None, false, &open));
        assert!(!details.due("b", false));
        for index in 0..MAX_KEPT {
            details.store(index.to_string(), detail(), false, &|key| key == "a");
        }
        assert!(details.calls.contains_key("a") && details.calls.len() <= MAX_KEPT);
    }

    #[test]
    fn management_bot_chat_patches_are_colored_by_line() {
        let patch = "--- a/x\n+++ b/x\n@@ -1,3 +1,3 @@\n same\n-old\n+new\n--- not a header";
        let lines = patch_lines(patch).collect::<Vec<_>>();
        assert_eq!(
            lines,
            [
                ("@@ -1,3 +1,3 @@", MUTED),
                (" same", TEXT),
                ("-old", REMOVED),
                ("+new", ADDED),
                ("--- not a header", REMOVED)
            ]
        );
        let file = |added, removed| ManagementFileChange {
            path: "x".into(),
            added,
            removed,
        };
        assert!(change_notes(&[]).is_empty());
        let notes = change_notes(&[file(2, 1), file(3, 0)]);
        assert_eq!((notes[0].0.as_str(), notes[1].0.as_str()), ("+5", "−1"));
        assert_eq!(shortened("字字", 4), "字");
    }
}
