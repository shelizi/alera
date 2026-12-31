//! What can be done with someone who works, in the working list and on the
//! board: stopping an answer, closing an Agent, opening it again.
use super::{rooms_working::*, *};
use gpui_kit::component::button::Button;

const NOT_STOPPED: &str = "The answer could not be stopped. Try again.";
const NOTHING_STOPPED: &str = "Nothing was stopped, because it works on something else.";
const NOT_CLOSED: &str = "The Agent could not be closed. Open its Terminal to check it.";
const NOT_REOPENED: &str = "The Agent could not be opened again. Its worktree may be in use.";
pub(super) const REMOTE_CHECK_FAILED: &str = "The other computer could not be asked. Try again.";

/// What the user has to know before an Agent is closed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RoomClosing {
    pub id: String,
    pub name: String,
    pub working: bool,
    pub changes: u64,
}

impl NativeManagementPanel {
    pub(super) fn stop_room_answer(&mut self, bot: &str, cx: &mut Context<Self>) {
        let done = |panel: &mut Self, answer: Option<Value>, _: &mut Context<Self>| {
            if answer.is_some_and(|answer| answer["stopped"] != true) {
                panel.rooms.error = Some(NOTHING_STOPPED);
            }
        };
        self.change_room("stopRoomAnswer", json!({"botId":bot}), NOT_STOPPED, done, cx);
    }

    /// The lead that the button of the empty composer stops.
    pub(super) fn stoppable_lead(&self, cx: &gpui::App) -> Option<String> {
        let lead = self.known_lead().filter(|lead| lead.works)?;
        let empty = self.room_draft()?.read(cx).query().trim().is_empty();
        let empty = empty && self.rooms.files.is_empty();
        let stops = empty && !self.rooms.starts && self.goes_to_lead();
        (stops && self.room_can("stopAnswer")).then(|| lead.id.clone())
    }

    /// The Host asks back when the Agent works or left changes behind.
    pub(super) fn close_worker(
        &mut self,
        id: &str,
        name: &str,
        confirmed: bool,
        cx: &mut Context<Self>,
    ) {
        self.rooms.closing = None;
        self.rooms.left_behind = None;
        let request = json!({"assignmentId":id,"confirmed":confirmed});
        let (id, name) = (id.to_owned(), name.to_owned());
        let done = move |panel: &mut Self, answer: Option<Value>, _: &mut Context<Self>| {
            let changes = answer.as_ref().and_then(|answer| answer.get("changes"));
            let changes = changes.map(Value::as_u64);
            if answer.as_ref().is_some_and(|answer| answer["closed"] == true) {
                panel.rooms.left_behind =
                    changes.filter(|left| *left != Some(0)).map(|left| (name, left));
                return;
            }
            let answer = answer.filter(|answer| answer["closed"] == false);
            panel.rooms.closing = answer.map(|answer| RoomClosing {
                id,
                name,
                working: answer["working"] == true,
                changes: answer["changes"].as_u64().unwrap_or(0),
            });
        };
        self.change_room("closeRoomWorker", request, NOT_CLOSED, done, cx);
    }

    /// Only what the Host offers for this one.
    pub(super) fn work_buttons(
        &self,
        prefix: &str,
        one: &RoomBusy,
        cx: &mut Context<Self>,
    ) -> Vec<Button> {
        let enabled = !self.rooms.busy;
        let button = |label: &'static str| {
            let id = gpui::SharedString::from(format!("{prefix}-{label}"));
            action(id, self.t(label), enabled || label == "Open")
                .xsmall()
                .flex_shrink_0()
        };
        let mut buttons = Vec::new();
        if let Some(bot) = one.bot.clone().filter(|_| self.room_can("stopAnswer")) {
            buttons.push(button("Stop").on_click(cx.listener(move |panel, _, _, cx| {
                panel.stop_room_answer(&bot, cx);
            })));
        }
        if let Some(item) = &one.item {
            let (id, name) = (item.id.clone(), item.profile_name.clone());
            if item.remote.as_ref().is_some_and(|remote| remote.can_check) {
                let id = id.clone();
                buttons.push(button("Check Again").on_click(cx.listener(
                    move |panel, _, _, cx| {
                        panel.change_room(
                            "checkRemoteWork",
                            json!({"assignmentId":id}),
                            REMOTE_CHECK_FAILED,
                            |_, _, _| {},
                            cx,
                        );
                    },
                )));
            }
            // A Bot has no Terminal to close, so its work can be stopped here.
            if item.worker_bot_id.is_some() && item.state.is_active() {
                let work = json!({"assignmentId":id});
                buttons.push(button("Stop").on_click(cx.listener(move |panel, _, _, cx| {
                    let work = work.clone();
                    panel.change_room("stopAssignment", work, NOT_STOPPED, |_, _, _| {}, cx);
                })));
            }
            if item.remote.as_ref().is_some_and(|remote| !remote.stopping)
                && item.state.is_active()
            {
                let item = item.clone();
                buttons.push(button("Stop").on_click(cx.listener(
                    move |panel, _, window, cx| panel.stop_work(&item, window, cx),
                )));
            }
            if item.can_close && self.room_can("close") {
                let id = id.clone();
                buttons.push(button("Close").on_click(cx.listener(move |panel, _, _, cx| {
                    panel.close_worker(&id, &name, false, cx);
                })));
            }
            if item.can_reopen && self.room_can("reopen") {
                buttons.push(button("Reopen").on_click(cx.listener(move |panel, _, _, cx| {
                    let request = json!({"assignmentId":id});
                    panel.change_room(
                        "reopenRoomWorker",
                        request,
                        NOT_REOPENED,
                        |_, _, _| {},
                        cx,
                    );
                })));
            }
        }
        if let Some(place) = one.place.clone() {
            buttons.push(
                button("Open")
                    .child(icon(UiIcon::External, 12., MUTED).flex_shrink_0())
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        panel.open_room_place(place.clone(), cx);
                    })),
            );
        }
        buttons
    }

    /// Asks before work ends or changes are left behind.
    /// Closing never touches the files, so this only tells about them.
    pub(super) fn left_behind(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let (name, changes) = self.rooms.left_behind.as_ref()?;
        let text = match changes {
            Some(count) => self.tf(
                "{name} was closed. Files with uncommitted changes in its worktree: {count}. They stay as they are.",
                &[("name", name), ("count", &count.to_string())],
            ),
            None => self.tf(
                "{name} was closed. Git could not tell whether its worktree has uncommitted changes.",
                &[("name", name)],
            ),
        };
        let close = action("room-left-behind-close", self.t("Close"), true).xsmall();
        Some(
            div()
                .px_3()
                .py_1()
                .flex()
                .items_center()
                .gap_2()
                .text_xs()
                .child(div().flex_1().min_w_0().child(text))
                .child(close.on_click(cx.listener(|panel, _, _, cx| {
                    panel.rooms.left_behind = None;
                    cx.notify();
                }))),
        )
    }

    pub(super) fn closing_question(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let closing = self.rooms.closing.clone()?;
        let line = |text: String| div().text_xs().text_color(rgb(MUTED)).child(text);
        let changes = closing.changes.to_string();
        let working = closing
            .working
            .then(|| self.t("This Agent is still working, and its work ends now."));
        // The Host asks back without a reason only when it could not find out.
        let unsure = (!closing.working && closing.changes == 0)
            .then(|| self.t("Git could not tell whether its worktree has uncommitted changes."));
        let left = (closing.changes > 0).then(|| {
            self.tf(
                "Files with uncommitted changes in its worktree: {count}. They stay as they are.",
                &[("count", &changes)],
            )
        });
        let kept = self.t("The conversation stays in the history and can be opened again.");
        let name = closing.name.clone();
        let card = div()
            .w_full()
            .p_3()
            .flex()
            .flex_col()
            .gap_1()
            .rounded(px(10.))
            .border_1()
            .border_color(rgb(AGENT_WAITING))
            .bg(rgb(ELEVATED))
            .child(
                div()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(self.tf("Close {name}?", &[("name", &closing.name)])),
            )
            .children(working.into_iter().chain(unsure).chain(left).chain([kept]).map(line))
            .child(
                div()
                    .pt_1()
                    .flex()
                    .gap_2()
                    .child(
                        action("management-room-close-cancel", self.t("Cancel"), true).on_click(
                            cx.listener(|panel, _, _, cx| {
                                panel.rooms.closing = None;
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        action(
                            "management-room-close-confirm",
                            self.t("Close"),
                            !self.rooms.busy,
                        )
                        .on_click(cx.listener(move |panel, _, _, cx| {
                            panel.close_worker(&closing.id, &name, true, cx);
                        })),
                    ),
            );
        Some(transcript_view::column(card))
    }
}
