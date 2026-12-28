//! Workers of a Bot as cards in its chat, updated in place while they run.
use super::{
    center_tabs::BotChatEvent, rooms_accept::{accept_request, main_button, NOT_ACCEPTED},
    transcript_line::TranscriptLine, *,
};
use alera_gpui_desktop::management_bot_work::{Assignment, AssignmentState};

const NOT_STOPPED: &str = "The worker could not be stopped. Open its Terminal to check it.";
const NOT_CHANGED: &str = "The Bot could not be changed. Try again.";
const WORKER_GONE: &str = "The Terminal of this worker is gone.";
const REPORT_LINES: usize = 3;

fn look(state: AssignmentState) -> (UiIcon, u32) {
    match state {
        AssignmentState::Preparing | AssignmentState::Running => (UiIcon::Loading, MUTED),
        AssignmentState::NeedsInput => (UiIcon::Warning, AGENT_WAITING),
        AssignmentState::Reported => (UiIcon::Checks, AGENT_WAITING),
        AssignmentState::Accepted => (UiIcon::Success, AGENT_DONE),
        AssignmentState::Stopped => (UiIcon::Stop, MUTED),
        AssignmentState::Failed | AssignmentState::Lost => (UiIcon::Error, AGENT_BLOCKED),
        AssignmentState::Uncertain | AssignmentState::Unknown => (UiIcon::Warning, AGENT_BLOCKED),
    }
}

/// Assignments the actions in `messages` started, oldest first.
fn started<'a>(work: &'a BotWork, messages: &[ManagementMessage]) -> Vec<&'a Assignment> {
    messages
        .iter()
        .filter_map(|message| message.action_id.as_deref())
        .filter_map(|action| work.assignments.iter().find(|item| item.id == action))
        .collect()
}

/// One paragraph, because clamping counts the lines of each one separately.
fn folded_report(report: &str) -> String {
    report.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What follows the draft when a person answers a worker through its Bot.
fn with_reply(draft: &str, start: &str) -> String {
    if draft.trim().is_empty() {
        start.to_owned()
    } else {
        format!("{}\n{start}", draft.trim_end())
    }
}

impl LocalSession {
    pub(super) fn workers_layout(&self, messages: &[ManagementMessage]) -> u64 {
        let Some(work) = &self.history_work else {
            return 0;
        };
        let cards = started(work, messages)
            .into_iter()
            .map(|item| {
                let open = self.chat.open_reports.contains(&item.id);
                (item, work.waiting_reason(&item.id), open, self.chat.not_accepted.get(&item.id))
            })
            .collect::<Vec<_>>();
        history_hash(&cards)
    }
}

impl NativeManagementPanel {
    /// The workers of the Bot the shown chat belongs to.
    pub(super) fn chat_work(&self) -> Option<&std::sync::Arc<BotWork>> {
        if self.center {
            self.work.as_ref()
        } else {
            self.work_of_chat(self.selected.as_deref()?)
        }
    }

    pub(super) fn follow_work(
        &mut self,
        work: Option<std::sync::Arc<BotWork>>,
        cx: &mut Context<Self>,
    ) {
        if self.work != work {
            self.work = work;
            cx.notify();
        }
    }

    /// The card says the same and stays current.
    pub(super) fn has_worker_card(&self, receipt: &Value) -> bool {
        let (Some(chat), Some(work)) = (&self.selected, self.chat_work()) else {
            return false;
        };
        let action = receipt["actionId"].as_str();
        action.is_some_and(|action| work.of_action(chat, action).is_some())
    }

    pub(super) fn worker_cards(
        &self,
        id: &str,
        local: &LocalSession,
        row: &str,
        messages: &[ManagementMessage],
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let mut cards = div().w_full().min_w_0().flex().flex_col().gap_2();
        if let Some(work) = self.chat_work() {
            for item in started(work, messages) {
                if item.chat_id == id {
                    cards = cards.child(self.worker_card(local, work, item, row, cx));
                }
            }
        }
        cards.into_any_element()
    }

    fn worker_card(
        &self,
        local: &LocalSession,
        work: &BotWork,
        item: &Assignment,
        row: &str,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let (glyph, tint) = look(item.state);
        let open = local.chat.open_reports.contains(&item.id);
        let place = [&item.profile_name, &item.workspace_name]
            .into_iter()
            .filter(|part| !part.is_empty())
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" · ");
        let waiting = work.waiting_reason(&item.id).map(|reason| {
            self.tf(
                "The Bot was not told yet: {reason}",
                &[("reason", &self.t(reason))],
            )
        });
        let notes = item.error.as_deref().map(|error| self.t(error));
        let below = || div().min_w_0().pl(px(20.));
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .rounded(px(10.))
            .border_1()
            .border_color(rgb(BORDER_ACTIVE))
            .text_xs()
            .text_color(rgb(MUTED))
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(icon(glyph, 14., tint).flex_shrink_0())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .text_color(rgb(TEXT))
                            .child(item.title.clone()),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(rgb(tint))
                            .child(self.t(item.state.label())),
                    ),
            )
            .when(!place.is_empty(), |card| {
                card.child(below().truncate().child(place))
            })
            .when(!item.report.is_empty(), |card| {
                let (target, row) = (item.id.clone(), row.to_owned());
                let report = match (open, item.report_truncated) {
                    (false, _) => folded_report(&item.report),
                    (true, true) => format!("{}…", item.report),
                    (true, false) => item.report.clone(),
                };
                card.child(
                    below()
                        .id(gpui::SharedString::from(format!("worker-report-{target}")))
                        .cursor_pointer()
                        .text_color(rgb(TEXT))
                        .when(!open, |report| report.line_clamp(REPORT_LINES))
                        .child(report)
                        .on_click(cx.listener(move |panel, _, _, cx| {
                            panel.toggle_report(&target, &row, cx)
                        })),
                )
            })
            .children(
                notes
                    .into_iter()
                    .chain(waiting)
                    .map(|note| below().child(note)),
            )
            .child(self.worker_buttons(item, cx))
            .children(local.chat.not_accepted.get(&item.id).map(|reason| {
                below().text_color(rgb(AGENT_BLOCKED)).child(self.t(reason))
            }))
    }

    fn worker_buttons(&self, item: &Assignment, cx: &mut Context<Self>) -> gpui::Div {
        let enabled = !self.busy && self.fresh;
        let button = |label: &'static str, enabled| {
            let id = gpui::SharedString::from(format!("worker-{label}-{}", item.id));
            localized_action(self.locale, id, label, enabled).xsmall()
        };
        let mut row = div().pl(px(16.)).flex().flex_wrap().gap_1();
        if let Some(tab) = item.tab_id.clone() {
            let workspace = item.workspace_id.clone();
            row = row.child(button("Open Agent", true).on_click(cx.listener(
                move |panel, _, _, cx| {
                    panel.error = None;
                    cx.emit(BotChatEvent::OpenWorker {
                        workspace: workspace.clone(),
                        tab: tab.clone(),
                    });
                },
            )));
        }
        if self.view["record"]["archived"] != true {
            let title = item.title.clone();
            row = row.child(
                button("Reply", true)
                    .on_click(cx.listener(move |panel, _, _, cx| panel.reply_about(&title, cx))),
            );
        }
        if item.state == AssignmentState::Reported {
            let id = item.id.clone();
            let name = gpui::SharedString::from(format!("worker-Accept-{id}"));
            let accept = main_button(name, self.t("Accept"), UiIcon::Check, AGENT_DONE, enabled, cx);
            row = row.items_center().child(accept.on_click(
                cx.listener(move |panel, _, _, cx| panel.accept_work(id.clone(), cx)),
            ));
        }
        if item.state.is_active() {
            let id = item.id.clone();
            row = row.child(button("Stop", enabled).on_click(cx.listener(
                move |panel, _, _, cx| {
                    let payload = json!({"assignmentId":id});
                    panel.change_work("stopAssignment", payload, NOT_STOPPED, cx);
                },
            )));
        }
        row
    }

    /// Says why a Bot starts no workers, and lets a person end it.
    pub(super) fn paused_work_line(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let work = self.chat_work()?;
        let note = work.paused_note()?;
        let bot = work.bot_id.clone();
        Some(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .items_center()
                .gap_2()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(div().min_w_0().child(self.t(note)))
                .child(
                    localized_action(
                        self.locale,
                        "management-resume-workers",
                        "Resume",
                        !self.busy && self.fresh,
                    )
                    .xsmall()
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        let payload = json!({"botId":bot,"paused":false});
                        panel.change_work("setBotWorkPaused", payload, NOT_CHANGED, cx);
                    })),
                ),
        )
    }

    /// What Alera told the Bot, folded because the cards already show it.
    pub(super) fn notice(
        &self,
        message: &ManagementMessage,
        local: &LocalSession,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let open = local.chat.full_prompts.contains(&message.key);
        let key = message.key.clone();
        let line = TranscriptLine {
            id: format!("management-notice-{key}"),
            icon: Some((UiIcon::Activity, MUTED)),
            label: self.t("Alera reported about workers"),
            open: Some(open),
            ..Default::default()
        }
        .render()
        .on_click(cx.listener(move |panel, _, _, cx| {
            if let Some(local) = panel.selected_local() {
                if !local.chat.full_prompts.remove(&key) {
                    local.chat.full_prompts.insert(key.clone());
                }
                local.history_list.pause_following_tail();
                local.dirty_row(&format!("message:{key}"));
            }
            cx.notify();
        }));
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .items_start()
            .child(line)
            .when(open, |body| {
                body.child(
                    div()
                        .min_w_0()
                        .pl(px(20.))
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(message.text.clone()),
                )
            })
            .into_any_element()
    }

    pub(super) fn toggle_report(&mut self, id: &str, row: &str, cx: &mut Context<Self>) {
        if let Some(local) = self.selected_local() {
            if !local.chat.open_reports.remove(id) {
                local.chat.open_reports.insert(id.to_owned());
            }
            local.history_list.pause_following_tail();
            local.dirty_row(row);
        }
        cx.notify();
    }

    /// The Bot passes it on, so it knows what its worker was told.
    pub(super) fn reply_about(&mut self, title: &str, cx: &mut Context<Self>) {
        let start = self.tf("About \"{title}\": ", &[("title", title)]);
        let Some(local) = self.selected_local() else {
            return;
        };
        local.draft.update(cx, |input, cx| {
            let text = with_reply(input.query(), &start);
            input.set_query(&text, cx);
        });
        self.focus_new_draft = self.selected.clone();
        cx.notify();
    }

    /// Its card tells why it was not accepted.
    fn accept_work(&mut self, id: String, cx: &mut Context<Self>) {
        let chat = self.selected.clone().unwrap_or_default();
        if let Some(local) = self.local.get_mut(&chat) {
            local.chat.not_accepted.remove(&id);
        }
        self.request(
            "acceptAssignment",
            accept_request(&id),
            move |panel, result, cx| match result {
                Ok(answer) => {
                    if let Some(work) = BotWork::read(&answer) {
                        cx.emit(BotChatEvent::WorkChanged(work));
                    }
                }
                Err(error) => {
                    let reason = host_reason(&error).unwrap_or(NOT_ACCEPTED).to_owned();
                    if let Some(local) = panel.local.get_mut(&chat) {
                        panel.error = None;
                        local.chat.not_accepted.insert(id, reason);
                    }
                }
            },
            cx,
        );
    }

    fn change_work(
        &mut self,
        method: &'static str,
        payload: Value,
        failure: &'static str,
        cx: &mut Context<Self>,
    ) {
        self.request(
            method,
            payload,
            move |panel, result, cx| match result.ok().as_ref().and_then(BotWork::read) {
                Some(work) => cx.emit(BotChatEvent::WorkChanged(work)),
                None => panel.error = Some(failure.into()),
            },
            cx,
        );
    }
}

impl Workbench {
    /// Follows the same path as the Agent rows of the sidebar.
    pub(super) fn open_worker(&mut self, workspace: &str, tab: &str, cx: &mut Context<Self>) {
        let handle = self
            .terminals
            .sessions
            .iter()
            .find(|session| {
                session.running && session.workspace_id == workspace && session.tab_id == tab
            })
            .map(|session| session.handle.clone());
        if let Some(handle) = handle {
            return self.open_sidebar_agent_tab(handle, workspace.into(), tab.into(), cx);
        }
        let page = self.bot_chat_page().filter(|_| self.bot_chat_shown());
        if let Some(page) = page.or_else(|| self.management_panel.clone()) {
            page.update(cx, |page, cx| {
                page.error = Some(WORKER_GONE.into());
                cx.notify();
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str) -> Assignment {
        Assignment {
            id: id.into(),
            ..Default::default()
        }
    }

    #[test]
    fn management_bot_chat_shows_workers_in_the_order_they_started() {
        let line = |action: Option<&str>| ManagementMessage {
            kind: "Status",
            action_id: action.map(str::to_owned),
            ..Default::default()
        };
        let work = BotWork {
            // The Host lists the newest first.
            assignments: vec![item("b"), item("a")],
            ..Default::default()
        };
        let messages = [
            line(Some("a")),
            line(None),
            line(Some("not a worker")),
            line(Some("b")),
        ];
        let ids = started(&work, &messages)
            .iter()
            .map(|item| item.id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(ids, ["a", "b"]);
    }

    #[test]
    fn management_bot_chat_reply_keeps_what_was_already_written() {
        assert_eq!(with_reply(" \n", "About \"x\": "), "About \"x\": ");
        assert_eq!(
            with_reply("First.\n", "About \"x\": "),
            "First.\nAbout \"x\": "
        );
    }
}
