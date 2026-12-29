//! Taking a message back to write it again, and continuing in a new chat.
use super::{
    center_tabs::BotChatEvent, chat_project::ChatProject, chat_sending::turn_active,
    prompt_queue::Prompt, *,
};

/// The message before which a copy of the chat ends, for a fork after
/// `answer`. None stands for the whole chat.
fn fork_end<'a>(messages: &'a [ManagementMessage], answer: &str) -> Option<&'a ManagementMessage> {
    let at = messages.iter().position(|message| message.key == answer)?;
    messages[at..].iter().find(|message| message.starts_turn())
}

fn quoted(draft: &str, text: &str) -> String {
    let mut out = draft.trim_end().to_owned();
    if !out.is_empty() {
        out.push_str("\n\n");
    }
    for line in text.trim().lines() {
        out.push_str(if line.is_empty() { ">" } else { "> " });
        out.push_str(line);
        out.push('\n');
    }
    out.push('\n');
    out
}

fn prompt_of(message: &ManagementMessage) -> Prompt {
    Prompt {
        text: message.text.clone(),
        files: message.attachments.clone(),
        project: message.project.clone().map(|(id, name)| ChatProject { id, name }),
    }
}

impl NativeManagementPanel {
    /// Whether this chat can be changed at all, and whether it can right now.
    pub(super) fn branching(&self) -> Option<bool> {
        if !self.chat_features() || self.view["record"]["archived"] == true {
            return None;
        }
        Some(
            matches!(self.phase(), "ready" | "stopped" | "failed")
                && self
                    .selected_chat()
                    .is_some_and(|chat| chat.outgoing.is_none()),
        )
    }

    pub(super) fn quote(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(local) = self.selected.as_ref().and_then(|id| self.local.get(id)) else {
            return;
        };
        local.draft.clone().update(cx, |input, cx| {
            let next = quoted(input.query(), text);
            input.set_query(&next, cx);
        });
        self.focus_new_draft = self.selected.clone();
        cx.notify();
    }

    fn message(&self, key: &str) -> Option<&ManagementMessage> {
        self.messages.iter().find(|message| message.key == key)
    }

    /// Runs once the person agreed.
    pub(super) fn rewind(&mut self, key: &str, cx: &mut Context<Self>) {
        self.confirm_edit = None;
        cx.notify();
        if self.branching() != Some(true) || !self.fresh || self.busy {
            self.error = Some("The chat is busy. Try again in a moment.".into());
            return;
        }
        let (Some(id), Some(message)) = (self.selected.clone(), self.message(key)) else {
            return;
        };
        let Some((generation, cursor)) = message.place() else {
            return;
        };
        let prompt = prompt_of(message);
        let payload = json!({"managementSessionId":id,"expectedRevision":self.view["record"]["revision"],
            "generation":generation,"cursor":cursor});
        self.request(
            "rewindSession",
            payload,
            move |panel, result, cx| {
                if !result.is_ok_and(|view| view["record"]["id"] == id) {
                    return;
                }
                let Some(local) = panel.local.get_mut(&id) else {
                    return;
                };
                // Follow-ups were written for the answer that is gone.
                local.chat.queue.pause();
                if !local.draft_is_empty(cx) {
                    let text = local.draft.read(cx).query().to_owned();
                    let files = std::mem::take(&mut local.chat.files.ready);
                    let project = local.chat.project.take();
                    local.chat.queue.restore(Prompt { text, files, project });
                }
                local.chat.reveal.reset();
                local.fill_draft(prompt, cx);
                if panel.selected.as_ref() == Some(&id) {
                    panel.focus_new_draft = Some(id);
                    panel.follow = true;
                }
            },
            cx,
        );
    }

    /// Continues in a new chat: before a message of the person, which is then
    /// ready to be changed, or after an answer.
    pub(super) fn fork(&mut self, key: &str, cx: &mut Context<Self>) {
        if self.branching() != Some(true) || !self.fresh || self.busy {
            self.error = Some("The chat is busy. Try again in a moment.".into());
            return cx.notify();
        }
        let (Some(source), Some(message)) = (self.selected.clone(), self.message(key)) else {
            return;
        };
        let (end, prompt) = if message.kind == "You" {
            (Some(message), prompt_of(message))
        } else {
            (fork_end(&self.messages, key), Prompt::default())
        };
        let target = uuid::Uuid::new_v4().to_string();
        let title = field(&self.view["record"], "title");
        let title = chat_template(self.locale, "{title} (Fork)", "title", &title);
        let mut payload =
            json!({"sourceSessionId":source,"managementSessionId":target,"title":title});
        if let Some(end) = end {
            let Some((generation, cursor)) = end.place() else {
                return;
            };
            payload["generation"] = json!(generation);
            payload["cursor"] = json!(cursor);
        }
        let of_bot = self.center || self.is_bot_chat(&source);
        self.request(
            "forkBotSession",
            payload,
            move |panel, result, cx| {
                if !result.is_ok_and(|view| view["record"]["id"] == target) {
                    return;
                }
                if of_bot {
                    cx.emit(BotChatEvent::Branched {
                        chat: target,
                        prompt,
                    });
                } else if panel.selected.as_ref() == Some(&source) {
                    panel.select(Some(target.clone()), cx);
                    panel.continue_with(&target, prompt, cx);
                }
            },
            cx,
        );
    }

    /// The Agent of a Bot chat changes in place; the next one reads what was
    /// said so far.
    pub(super) fn keeps_chat_with_agent(&self) -> bool {
        self.center
            || self
                .selected
                .as_ref()
                .is_some_and(|id| self.is_bot_chat(id))
    }

    pub(super) fn change_chat_agent(&mut self, provider: &str, cx: &mut Context<Self>) {
        self.quick_agent_choices = None;
        cx.notify();
        let record = &self.view["record"];
        let Some(id) = self.selected.clone().filter(|id| record["id"] == **id) else {
            return;
        };
        if self.busy || !self.fresh || record["provider"] == provider {
            return;
        }
        let payload = json!({"managementSessionId":id,"expectedRevision":record["revision"],
            "provider":provider});
        self.request(
            "switchAgent",
            payload,
            move |panel, result, _| {
                if result.is_ok_and(|view| view["record"]["id"] == id)
                    && panel.selected.as_ref() == Some(&id)
                {
                    panel.warm_started = None;
                    panel.focus_new_draft = Some(id);
                }
            },
            cx,
        );
    }

    /// Prepares the composer of a chat that was just opened.
    pub(super) fn continue_with(&mut self, chat: &str, prompt: Prompt, cx: &mut Context<Self>) {
        self.list_due = true;
        self.focus_new_draft = Some(chat.to_owned());
        if let Some(local) = self.local.get_mut(chat).filter(|_| !prompt.is_empty()) {
            local.fill_draft(prompt, cx);
        }
    }

    pub(super) fn edit_question(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let key = self.confirm_edit.clone()?;
        let t = |source| chat_text(self.locale, source);
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .bg(gpui::rgba(0x10101099))
                .flex()
                .items_center()
                .justify_center()
                .p_4()
                .child(
                    div()
                        .max_w(px(420.))
                        .p_4()
                        .rounded_xl()
                        .border_1()
                        .border_color(rgb(BORDER_ACTIVE))
                        .bg(rgb(ELEVATED))
                        .shadow_md()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(t("Edit Message")),
                        )
                        .child(div().text_sm().child(t("This removes this message and everything after it from the chat. Files that were changed stay as they are.")))
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap_2()
                                .child(
                                    action("management-edit-cancel", t("Cancel"), true).on_click(
                                        cx.listener(|panel, _, _, cx| {
                                            panel.confirm_edit = None;
                                            cx.notify();
                                        }),
                                    ),
                                )
                                .child(
                                    gpui_kit::component::button::Button::new(
                                        "management-edit-confirm",
                                    )
                                    .small()
                                    .primary()
                                    .bg(rgb(TEXT))
                                    .child(
                                        div().text_color(rgb(BG)).child(t("Edit Message")),
                                    )
                                    .disabled(turn_active(self.phase()))
                                    .on_click(cx.listener(
                                        move |panel, _, _, cx| panel.rewind(&key, cx),
                                    )),
                                ),
                        ),
                ),
        )
    }
}

#[cfg(test)]
#[test]
fn management_bot_chat_forks_after_an_answer_and_quotes_it() {
    let row = |key: &str, kind| ManagementMessage {
        key: key.into(),
        kind,
        ..Default::default()
    };
    let messages = [
        row("g:1", "You"),
        row("g:2", "Agent"),
        row("g:3", "Status"),
        row("g:4", "You"),
        row("g:5", "Agent"),
    ];
    let end = |key| fork_end(&messages, key).map(|message| message.key.as_str());
    assert_eq!(end("g:2"), Some("g:4"));
    assert_eq!(end("g:5"), None, "the whole chat");
    assert_eq!(messages[3].place(), Some(("g", 4)));
    assert_eq!(quoted("", "a\n\nb\n"), "> a\n>\n> b\n\n");
    assert_eq!(quoted("Why?\n", "a"), "Why?\n\n> a\n\n");
}
