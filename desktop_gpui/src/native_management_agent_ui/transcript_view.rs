//! Transcript rows: one centered reading column without cards around messages.
use alera_gpui_desktop::editor_chat_context::split_editor_context;
use super::{
    markdown_view::markdown_blocks,
    chat_project::project_tag,
    prompt_queue::Prompt,
    transcript_line::{opened, TranscriptLine},
    transcript_rows::{turn_label, RowKind, TranscriptRow, TurnState},
    *,
};

/// Reading width of the transcript and of the composer below it.
const COLUMN_WIDTH: f32 = 736.;
pub(super) const TEXT_SIZE: f32 = 13.;
pub(super) const TEXT_LINE: f32 = 20.;
/// A prompt beyond either bound starts folded.
const FOLD_CHARS: usize = 600;
const FOLD_LINES: usize = 8;

/// Centers `content` and keeps it readable on a wide page.
pub(super) fn column(content: impl IntoElement) -> gpui::Div {
    div().w_full().px_3().flex().justify_center().child(
        div()
            .w_full()
            .min_w_0()
            .max_w(px(COLUMN_WIDTH))
            .text_size(px(TEXT_SIZE))
            .line_height(px(TEXT_LINE))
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
        let content = match row.kind {
            RowKind::Turn {
                state,
                elapsed_ms,
                open,
            } => self.turn_bar(id, &row.key, state, elapsed_ms, open, cx),
            RowKind::Tools => self.tool_run(id, messages, row.live, cx),
            RowKind::Thought => self.thought(messages, local, cx).into_any_element(),
            RowKind::Changes => self.changes_card(local, &row.key, messages, cx),
            RowKind::Workers => self.worker_cards(id, local, &row.key, messages, cx),
            RowKind::Routine { .. } | RowKind::Routines { .. } => {
                self.routine_row(id, &row.key, row.kind, messages, cx)
            }
            RowKind::Reminder => div()
                .min_w_0()
                .pl(px(20.))
                .text_xs()
                .text_color(rgb(MUTED))
                .child(messages[0].text.clone())
                .into_any_element(),
            RowKind::Message => {
                let message = &messages[0];
                match message.kind {
                    "You" => self.prompt_bubble(id, message, cx),
                    "Notice" => self.notice(message, local, cx),
                    "Agent" => self.answer(id, message, row, index, cx),
                    _ if message.action_id.is_some() => {
                        let action = message.action_id.as_deref().unwrap_or_default();
                        self.action_line(action, message, local, cx)
                    }
                    _ => div()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(self.status_text(&message.text))
                        .into_any_element(),
                }
            }
        };
        let shows = !row.kind.is_summary();
        let row = self
            .marked(column(content), if shows { messages } else { &[] })
            .pb(px(row.gap));
        let from = local.chat.seen.unread_from.as_ref();
        if from.is_none_or(|from| messages.iter().all(|message| message.key != *from)) {
            return row.into_any_element();
        }
        div()
            .w_full()
            .flex()
            .flex_col()
            .child(column(self.unread_line()))
            .child(row)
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

    pub(super) fn thought(
        &self,
        thoughts: &[ManagementMessage],
        local: &LocalSession,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let key = thoughts[0].key.clone();
        let open = local.chat.open_thoughts.contains(&key);
        let row = TranscriptLine {
            id: format!("management-thought-{key}"),
            icon: Some((UiIcon::Thought, MUTED)),
            label: chat_text(self.locale, "Thought"),
            open: Some(open),
            ..Default::default()
        }
        .render()
        .on_click(cx.listener(move |panel, _, _, cx| panel.toggle_thought(&key, cx)));
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .items_start()
            .child(row)
            .when(open, |body| body.child(self.thought_text(thoughts, cx)))
    }

    fn toggle_thought(&mut self, key: &str, cx: &mut Context<Self>) {
        let id = self.selected.clone();
        if let Some(local) = id.and_then(|id| self.local.get_mut(&id)) {
            if !local.chat.open_thoughts.remove(key) {
                local.chat.open_thoughts.insert(key.to_owned());
            }
            local.history_list.pause_following_tail();
        }
        self.sync_markdown(cx);
        cx.notify();
    }

    fn thought_text(&self, thoughts: &[ManagementMessage], cx: &mut Context<Self>) -> gpui::Div {
        let texts = thoughts
            .iter()
            .map(|thought| match self.markdown.get(&thought.text) {
                Some((blocks, _)) => markdown_blocks(self.locale, blocks, &thought.key, cx),
                None => div().child(thought.text.clone()).into_any_element(),
            })
            .collect::<Vec<_>>();
        opened(texts).w_full().py_1().gap_2().text_color(rgb(MUTED))
    }

    fn history_header(&self, id: &str, cx: &mut Context<Self>) -> gpui::Div {
        let cache = self.caches.get(id);
        div()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            // A Bot page floats its name over the top.
            .pt(px(if self.center { 48. } else { 40. }))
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
            .px(px(14.))
            .py(px(10.))
            .rounded(px(14.))
            .bg(rgb(ELEVATED))
    }

    fn prompt_bubble(
        &self,
        id: &str,
        message: &ManagementMessage,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let key = format!("management-message-{id}-{}", message.key);
        let (words, attached) = split_editor_context(&message.text);
        let words = super::rooms_close_question::own_answer_words(self.locale, words);
        let words = words.as_str();
        let folded = folded_prompt(words);
        let full = self
            .local
            .get(id)
            .is_some_and(|local| local.chat.full_prompts.contains(&message.key));
        let known = self.local.get(id).map(|local| &local.chat.files);
        let files =
            known.and_then(|known| self.sent_files(known, &key, &message.attachments, cx));
        let mut bubble = Self::bubble()
            .flex()
            .flex_col()
            .gap_2()
            .children(self.room_origin(id, message, cx))
            .children(attached.as_ref().map(|context| {
                self.editor_context_card(&format!("{key}-editor"), context, cx)
            }))
            .children(files)
            .when(!words.is_empty(), |bubble| {
                let shown = match folded {
                    Some(start) if !full => format!("{start} …"),
                    _ => words.to_owned(),
                };
                bubble.child(markdown_view::plain_web_links(
                    self.locale,
                    format!("{key}-text"),
                    shown,
                    cx,
                ))
            })
            .children(message.project.as_ref().map(|(_, name)| project_tag(name)));
        if folded.is_some() {
            let (chat, target) = (id.to_owned(), message.key.clone());
            let label = if full {
                "Show Less"
            } else {
                "Show Full Message"
            };
            bubble = bubble.child(
                div()
                    .id(gpui::SharedString::from(format!("{key}-fold")))
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .cursor_pointer()
                    .hover(|style| style.text_color(rgb(TEXT)))
                    .child(chat_text(self.locale, label))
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
            );
        }
        div()
            .group(gpui::SharedString::from(key.clone()))
            .w_full()
            .flex()
            .flex_col()
            .items_end()
            .child(bubble)
            .child(self.message_actions(&key, message, None, cx))
            .into_any_element()
    }

    /// A small line on a message of the group chat. It opens to everything
    /// that was sent, and is remembered beside the opened long prompts.
    fn room_origin(
        &self,
        id: &str,
        message: &ManagementMessage,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let origin = message.room.as_ref()?;
        let opened = format!("room:{}", message.key);
        let open = self
            .local
            .get(id)
            .is_some_and(|local| local.chat.full_prompts.contains(&opened));
        let label = match &origin.lead {
            Some(lead) => chat_template(self.locale, "From {name}", "name", lead),
            None => chat_text(self.locale, "Group Chat"),
        };
        let (chat, target) = (id.to_owned(), message.key.clone());
        let line = TranscriptLine {
            id: format!("management-room-origin-{id}-{}", message.key),
            label,
            open: Some(open),
            ..Default::default()
        }
        .render()
        .on_click(cx.listener(move |panel, _, _, cx| {
            if let Some(local) = panel.local.get_mut(&chat) {
                if !local.chat.full_prompts.remove(&opened) {
                    local.chat.full_prompts.insert(opened.clone());
                }
                let row = format!("message:{target}");
                local
                    .history_dirty
                    .extend(local.history_rows.iter().position(|item| item.key == row));
            }
            cx.notify();
        }));
        let sent = open.then(|| {
            div()
                .id(gpui::SharedString::from(format!(
                    "management-room-sent-{id}-{}",
                    message.key
                )))
                .max_h(px(240.))
                .overflow_y_scroll()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(markdown_view::plain_web_links(
                    self.locale,
                    format!("management-room-words-{id}-{}", message.key),
                    origin.sent.clone(),
                    cx,
                ))
        });
        Some(
            div()
                .flex()
                .flex_col()
                .items_end()
                .child(line)
                .children(sent),
        )
    }

    /// `index` is the place of the row in the list.
    fn answer(
        &self,
        id: &str,
        message: &ManagementMessage,
        row: &TranscriptRow,
        index: usize,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let key = format!("management-message-{id}-{}", message.key);
        let blocks = match &self.partial_answer {
            Some((partial, blocks)) if *partial == message.key => Some(blocks),
            _ => self.markdown.get(&message.text).map(|(blocks, _)| blocks),
        };
        let body = match blocks {
            Some(blocks) => markdown_blocks(self.locale, blocks, &key, cx),
            None => div().child(message.text.clone()).into_any_element(),
        };
        div()
            .group(gpui::SharedString::from(key.clone()))
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .child(body)
            .when(row.ends_answer, |answer| {
                answer.child(self.message_actions(&key, message, Some(index), cx))
            })
            .into_any_element()
    }

    fn turn_bar(
        &self,
        id: &str,
        key: &str,
        state: TurnState,
        elapsed_ms: Option<u64>,
        open: Option<bool>,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let elapsed = match state {
            // Moves with the polls of the turn.
            TurnState::Running => self.turn_elapsed_ms(),
            _ => elapsed_ms,
        };
        let row = TranscriptLine {
            id: format!("management-{key}"),
            label: turn_label(self.locale, state, elapsed),
            open,
            ..Default::default()
        }
        .render();
        let wrap = |row| div().w_full().flex().child(row).into_any_element();
        if open.is_none() {
            return wrap(row);
        }
        let (chat, key) = (id.to_owned(), key.to_owned());
        wrap(row.on_click(cx.listener(move |panel, _, _, cx| {
            if let Some(local) = panel.local.get_mut(&chat) {
                if !local.chat.open_turns.remove(&key) {
                    local.chat.open_turns.insert(key.clone());
                }
                // The line stays under the pointer instead of being pushed up.
                local.history_list.pause_following_tail();
                local.history_revision = None;
            }
            cx.notify();
        })))
    }

    /// The message that just left the composer.
    pub(super) fn sending_bubble(
        &self,
        id: &str,
        prompt: &Prompt,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let (text, _) = split_editor_context(&prompt.text);
        let known = self.local.get(id).map(|local| &local.chat.files);
        let files =
            known.and_then(|known| self.sent_files(known, "management-sending", &prompt.files, cx));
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
                    .when(!text.is_empty(), |bubble| bubble.child(shown))
                    .children(prompt.project.as_ref().map(|about| about.tag())),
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

    /// What the Agent does right now. It moves with the polls of a running
    /// turn, so it needs no animation frames.
    pub(super) fn activity_line(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let activity = self.activity()?;
        let step = self.pulse.elapsed().as_millis() as u64 / 175;
        let sign = if activity.waiting {
            icon(UiIcon::ShieldQuestion, 14., MUTED).flex_shrink_0()
        } else {
            crate::native_ui_icons::stepped_spinner(14., step, MUTED)
        };
        let thoughts = &self.messages[activity.thoughts.clone()];
        let key = thoughts.first().map(|thought| thought.key.clone());
        let open = key.as_ref().map(|key| {
            self.selected_chat()
                .is_some_and(|chat| chat.open_thoughts.contains(key))
        });
        let line = TranscriptLine {
            id: "management-activity".into(),
            label: activity.label,
            open,
            ..Default::default()
        }
        .render()
        .when_some(key, |line, key| {
            line.on_click(cx.listener(move |panel, _, _, cx| panel.toggle_thought(&key, cx)))
        });
        Some(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .min_w_0()
                        .child(sign)
                        .child(line),
                )
                .when(open == Some(true), |body| {
                    body.child(self.thought_text(thoughts, cx))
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
    let lines = "line\n".repeat(FOLD_LINES);
    assert_eq!(folded_prompt(&lines).unwrap().lines().count(), FOLD_LINES);
    assert_eq!(folded_prompt(lines.trim_end()), None);
}
