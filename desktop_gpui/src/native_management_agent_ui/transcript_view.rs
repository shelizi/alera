//! Transcript rows: one centered reading column without cards around messages.
use super::{
    markdown_view::markdown_blocks,
    prompt_queue::Prompt,
    transcript_rows::{duration_text, RowKind},
    *,
};

/// Reading width of the transcript and of the composer below it.
const COLUMN_WIDTH: f32 = 736.;
const LINE_HEIGHT: f32 = 26.;
/// A prompt beyond either bound starts folded.
const FOLD_CHARS: usize = 1200;
const FOLD_LINES: usize = 12;

/// Centers `content` and keeps it readable on a wide page.
pub(super) fn column(content: impl IntoElement) -> gpui::Div {
    div().w_full().px_3().flex().justify_center().child(
        div()
            .w_full()
            .min_w_0()
            .max_w(px(COLUMN_WIDTH))
            .child(content),
    )
}

/// The start of a long prompt, or None when all of it is shown.
fn folded_prompt(text: &str) -> Option<&str> {
    let lines = text
        .match_indices('\n')
        .nth(FOLD_LINES - 1)
        .map(|(at, _)| at);
    let chars = text.char_indices().nth(FOLD_CHARS).map(|(at, _)| at);
    let end = match (lines, chars) {
        (Some(a), Some(b)) => a.min(b),
        (a, b) => a.or(b)?,
    };
    Some(&text[..end])
}

/// One quiet line that may open to details.
pub(super) fn line(
    id: String,
    label: String,
    notes: Vec<(String, u32)>,
    open: Option<bool>,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(gpui::SharedString::from(id))
        .w_full()
        .min_h(px(LINE_HEIGHT))
        .flex()
        .items_center()
        .gap_1()
        .text_color(rgb(MUTED))
        .child(div().min_w_0().truncate().child(label))
        .children(notes.into_iter().map(|(note, color)| {
            div()
                .flex_shrink_0()
                .text_xs()
                .text_color(rgb(color))
                .child(note)
        }))
        .when_some(open, |line, open| {
            let chevron = if open {
                UiIcon::ChevronDown
            } else {
                UiIcon::ChevronRight
            };
            line.cursor_pointer()
                .hover(|style| style.text_color(rgb(TEXT)))
                .child(icon(chevron, 14., MUTED).flex_shrink_0())
        })
}

impl NativeManagementPanel {
    pub(super) fn history_row(
        &self,
        target: &str,
        index: usize,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let Some(id) = self.selected.as_ref().filter(|id| id.as_str() == target) else {
            return div().into_any_element();
        };
        let Some(local) = self.local.get(id) else {
            return div().into_any_element();
        };
        let Some(item) = local.history_rows.get(index) else {
            return div().into_any_element();
        };
        #[cfg(all(test, windows, feature = "kit-interaction-smoke"))]
        if let Some(rendered) = &self.smoke_rendered {
            rendered.borrow_mut().push(index);
        }
        match item.key.as_str() {
            "header" => return column(self.history_header(id, cx)).into_any_element(),
            "footer" => return column(self.history_footer(cx)).into_any_element(),
            _ => {}
        }
        let Some(row) = index.checked_sub(1).and_then(|at| local.chat.rows.get(at)) else {
            return div().into_any_element();
        };
        if row.range.end > self.messages.len() {
            return div().into_any_element();
        }
        let messages = &self.messages[row.range.clone()];
        let mut spaced = true;
        let content = match row.kind {
            RowKind::Turn { elapsed_ms, open } => self.turn_line(
                id,
                &row.key,
                elapsed_ms,
                (!messages.is_empty()).then_some(open),
                cx,
            ),
            RowKind::Tools => {
                let live = row.range.end == self.messages.len() && self.turn_live();
                return self
                    .marked(column(self.tool_run(id, messages, live, cx)), messages)
                    .pb_2()
                    .into_any_element();
            }
            RowKind::Thought => {
                let live = row.range.end == self.messages.len() && self.turn_live();
                return self
                    .marked(column(self.thought(messages, local, live, cx)), messages)
                    .pb_2()
                    .into_any_element();
            }
            RowKind::Message => {
                let message = &messages[0];
                // The slot for Copy is already a gap.
                spaced = message.kind == "Status";
                match message.kind {
                    "You" => self.prompt_bubble(id, message, cx),
                    "Agent" => self.answer(id, message, cx),
                    _ => div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(self.status_text(&message.text))
                        .into_any_element(),
                }
            }
        };
        self.marked(column(content), messages)
            .map(|row| if spaced { row.pb_4() } else { row.pb_1() })
            .into_any_element()
    }

    /// Shows which row Find stopped at.
    fn marked(&self, row: gpui::Div, messages: &[ManagementMessage]) -> gpui::Div {
        row.when(self.is_found(messages), |row| {
            row.border_l_2()
                .border_color(rgb(AGENT_WAITING))
                .bg(rgb(TOOLBAR))
        })
    }

    fn thought(
        &self,
        thoughts: &[ManagementMessage],
        local: &LocalSession,
        live: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let key = thoughts[0].key.clone();
        let open = local.chat.open_thoughts.contains(&key);
        let label = chat_text(self.locale, if live { "Thinking" } else { "Thought" });
        let target = key.clone();
        let row = line(
            format!("management-thought-{key}"),
            label,
            Vec::new(),
            Some(open),
        )
        .on_click(cx.listener(move |panel, _, _, cx| {
            let id = panel.selected.clone();
            if let Some(local) = id.and_then(|id| panel.local.get_mut(&id)) {
                if !local.chat.open_thoughts.remove(&target) {
                    local.chat.open_thoughts.insert(target.clone());
                }
                local.history_list.pause_following_tail();
            }
            panel.sync_markdown(cx);
            cx.notify();
        }));
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .child(row)
            .when(open, |body| {
                body.child(
                    div().pl_4().text_sm().text_color(rgb(MUTED)).children(
                        thoughts
                            .iter()
                            .map(|thought| match self.markdown.get(&thought.text) {
                                Some((blocks, _)) => {
                                    markdown_blocks(self.locale, blocks, &thought.key, cx)
                                }
                                None => div().child(thought.text.clone()).into_any_element(),
                            })
                            .collect::<Vec<_>>(),
                    ),
                )
            })
    }

    fn history_header(&self, id: &str, cx: &mut Context<Self>) -> gpui::Div {
        let cache = self.caches.get(id);
        div()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .pt_1()
            .pb_3()
            .when(
                cache.is_some_and(|c| c.has_older && !c.local_limit),
                |header| {
                    header.child(
                        localized_action(
                            self.locale,
                            "management-older",
                            "Load earlier messages",
                            self.fresh && !self.busy,
                        )
                        .on_click(cx.listener(|panel, _, _, cx| panel.older(cx))),
                    )
                },
            )
            .when(
                cache.is_some_and(|c| c.gap || c.pruned || c.local_limit),
                |header| {
                    header.child(
                        div().text_xs().text_color(rgb(MUTED)).child(
                            self.t("Earlier history is unavailable or limited by retention."),
                        ),
                    )
                },
            )
    }

    fn bubble() -> gpui::Div {
        div()
            .min_w_0()
            .max_w(gpui::relative(0.8))
            .px_3()
            .py_2()
            .rounded_xl()
            .border_1()
            .border_color(rgb(BORDER_ACTIVE))
            .bg(rgb(ELEVATED))
            .text_sm()
    }

    fn prompt_bubble(
        &self,
        id: &str,
        message: &ManagementMessage,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let key = format!("management-message-{id}-{}", message.key);
        let folded = folded_prompt(&message.text);
        let full = self
            .local
            .get(id)
            .is_some_and(|local| local.chat.full_prompts.contains(&message.key));
        let files = self.sent_files(id, &key, &message.attachments);
        let mut bubble = Self::bubble()
            .flex()
            .flex_col()
            .gap_2()
            .children(files)
            .when(!message.text.is_empty(), |bubble| {
                bubble.child(match folded {
                    Some(start) if !full => format!("{start} …"),
                    _ => message.text.clone(),
                })
            });
        if folded.is_some() {
            let (chat, target) = (id.to_owned(), message.key.clone());
            bubble = bubble.child(
                div().flex().justify_end().child(
                    action(
                        gpui::SharedString::from(format!("{key}-fold")),
                        chat_text(
                            self.locale,
                            if full {
                                "Show Less"
                            } else {
                                "Show Full Message"
                            },
                        ),
                        true,
                    )
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        if let Some(local) = panel.local.get_mut(&chat) {
                            if !local.chat.full_prompts.remove(&target) {
                                local.chat.full_prompts.insert(target.clone());
                            }
                            let row = format!("message:{target}");
                            local
                                .history_dirty
                                .extend(local.history_rows.iter().position(|item| item.key == row));
                        }
                        cx.notify();
                    })),
                ),
            );
        }
        div()
            .group(gpui::SharedString::from(key.clone()))
            .w_full()
            .flex()
            .flex_col()
            .items_end()
            .child(bubble)
            .child(self.message_actions(&key, message, false, cx))
            .into_any_element()
    }

    fn answer(
        &self,
        id: &str,
        message: &ManagementMessage,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let key = format!("management-message-{id}-{}", message.key);
        let blocks = match &self.partial_answer {
            Some((partial, blocks)) if *partial == message.key => Some(blocks),
            _ => self.markdown.get(&message.text).map(|(blocks, _)| blocks),
        };
        let body = match blocks {
            Some(blocks) => markdown_blocks(self.locale, blocks, &key, cx),
            None => div()
                .text_sm()
                .child(message.text.clone())
                .into_any_element(),
        };
        let newest = self
            .messages
            .iter()
            .rev()
            .find(|message| message.kind == "Agent")
            .is_some_and(|last| last.key == message.key);
        div()
            .group(gpui::SharedString::from(key.clone()))
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .child(body)
            .child(self.message_actions(&key, message, newest && !self.turn_live(), cx))
            .into_any_element()
    }

    fn turn_line(
        &self,
        id: &str,
        key: &str,
        elapsed_ms: Option<u64>,
        open: Option<bool>,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let label = match elapsed_ms {
            Some(ms) => chat_template(
                self.locale,
                "Worked for {duration}",
                "duration",
                &duration_text(ms),
            ),
            None => chat_text(self.locale, "Show work"),
        };
        let row = line(format!("management-{key}"), label, Vec::new(), open);
        if open.is_none() {
            return row.into_any_element();
        }
        let (chat, key) = (id.to_owned(), key.to_owned());
        row.on_click(cx.listener(move |panel, _, _, cx| {
            if let Some(local) = panel.local.get_mut(&chat) {
                if !local.chat.open_turns.remove(&key) {
                    local.chat.open_turns.insert(key.clone());
                }
                // The line stays under the pointer instead of being pushed up.
                local.history_list.pause_following_tail();
                local.history_revision = None;
            }
            cx.notify();
        }))
        .into_any_element()
    }

    /// The message that just left the composer.
    pub(super) fn sending_bubble(&self, id: &str, prompt: &Prompt) -> gpui::Div {
        let text = prompt.text.as_str();
        let files = self.sent_files(id, "management-sending", &prompt.files);
        let shown =
            folded_prompt(text).map_or_else(|| text.to_owned(), |start| format!("{start} …"));
        div()
            .w_full()
            .flex()
            .flex_col()
            .items_end()
            .child(
                Self::bubble()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(files)
                    .when(!text.is_empty(), |bubble| bubble.child(shown)),
            )
            .child(
                div()
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(chat_text(self.locale, "Sending…")),
            )
    }

    /// Moves with the polls of a running turn, so it needs no animation frames.
    pub(super) fn activity_line(&self) -> Option<gpui::Div> {
        let activity = self.activity()?;
        let step = self
            .turn_elapsed_ms()
            .map_or_else(|| self.pulse.elapsed().as_millis() as u64, |ms| ms)
            / 350
            % 3;
        let dots = (0..3).map(|dot| {
            div().size(px(5.)).rounded_full().bg(rgb(TEXT)).opacity(
                if activity.waiting || dot == step {
                    1.
                } else {
                    0.3
                },
            )
        });
        Some(
            div()
                .w_full()
                .min_h(px(LINE_HEIGHT))
                .flex()
                .items_center()
                .gap_2()
                .child(div().flex().flex_shrink_0().gap_1().children(dots))
                .child(div().min_w_0().truncate().child(activity.label))
                .when_some(activity.elapsed_ms, |line, ms| {
                    line.child(
                        div()
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(duration_text(ms)),
                    )
                }),
        )
    }
}

#[cfg(test)]
#[test]
fn management_bot_chat_folds_long_prompts_at_a_character() {
    assert_eq!(folded_prompt("short\nprompt"), None);
    assert_eq!(folded_prompt(&"字".repeat(FOLD_CHARS)), None);
    let long = "字".repeat(FOLD_CHARS + 1);
    assert_eq!(folded_prompt(&long).unwrap().chars().count(), FOLD_CHARS);
    let lines = "line\n".repeat(FOLD_LINES + 3);
    assert_eq!(folded_prompt(&lines).unwrap().lines().count(), FOLD_LINES);
}
