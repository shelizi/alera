//! Who works on something in the group chat, and what they say meanwhile.
use super::{
    center_tabs::BotChatEvent, markdown_view::markdown_blocks, transcript_rows::duration_text,
    transcript_view::column, *,
};
use alera_gpui_desktop::{
    management_bot_work::WorkerActivity, management_rooms::RoomMessage, visual_tokens::AGENT_WORKING,
};
use gpui_kit::component::menu::DropdownMenu as _;

const NOT_SET: &str = "The setting could not be changed. Try again.";

/// Someone who has a message or a task right now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct RoomBusy {
    /// Empty beside a message, which already names the Agent.
    pub name: String,
    /// Shows an approval or a question instead of working.
    pub waits: bool,
    pub since: Option<String>,
    /// Workspace and tab of its Terminal.
    pub place: Option<(String, String)>,
}

/// None when nobody knows, and when a clock is behind.
fn elapsed(since: Option<&str>) -> Option<String> {
    let since = chrono::DateTime::parse_from_rfc3339(since?).ok()?;
    let spent = chrono::Utc::now().signed_duration_since(since);
    Some(duration_text(u64::try_from(spent.num_milliseconds()).ok()?))
}

impl NativeManagementPanel {
    /// Everyone who works, the lead and the Bots first.
    pub(super) fn room_busy(&self) -> Vec<RoomBusy> {
        let mut bots = Vec::<(&str, &str)>::new();
        let lead = self.known_lead().filter(|lead| lead.works);
        bots.extend(lead.map(|lead| (lead.id.as_str(), lead.name.as_str())));
        for message in &self.rooms.page.messages {
            let answers = message.delivery.as_deref() == Some("answering");
            let target = message.target.as_ref().filter(|target| target.bot);
            if let Some(target) = target.filter(|_| answers && message.problem.is_none()) {
                if bots.iter().all(|(id, _)| *id != target.id) {
                    bots.push((&target.id, &target.name));
                }
            }
        }
        let bots = bots.into_iter().map(|(_, name)| RoomBusy {
            name: name.to_owned(),
            ..Default::default()
        });
        let state = self.rooms.state.iter();
        let workers = state.flat_map(|state| {
            let busy = |id: &String| state.reachable.contains(id);
            let mut workers = state.workers.iter().collect::<Vec<_>>();
            workers.retain(|worker| worker.is_busy() && busy(&worker.id));
            workers
        });
        let workers = workers.map(|worker| RoomBusy {
            name: worker.profile_name.clone(),
            waits: worker.activity == WorkerActivity::Waiting,
            since: worker.active_since.clone(),
            place: worker
                .tab_id
                .clone()
                .map(|tab| (worker.workspace_id.clone(), tab)),
        });
        bots.chain(workers).collect()
    }

    /// Who works on this message, or else what became of it.
    pub(super) fn room_progress(
        &self,
        message: &RoomMessage,
    ) -> (Option<RoomBusy>, Option<&'static str>) {
        let label = message.delivery_label();
        if message.delivery.as_deref() == Some("answering") && message.problem.is_none() {
            return (Some(RoomBusy::default()), None);
        }
        let page = &self.rooms.page;
        let told = message.target.as_ref().filter(|target| !target.bot);
        let told = told
            .filter(|_| page.open_messages().contains(message.id.as_str()))
            .and_then(|target| page.workers.get(&target.id));
        match told {
            Some(worker) if worker.is_busy() => (
                Some(RoomBusy {
                    waits: worker.activity == WorkerActivity::Waiting,
                    since: worker.active_since.clone(),
                    ..Default::default()
                }),
                None,
            ),
            Some(worker) if worker.silent => {
                (None, Some("Delivered, This Agent Reports No Progress"))
            }
            _ => (None, label),
        }
    }

    /// Turns with the polls while an Agent works, and says for how long.
    pub(super) fn busy_mark(&self, busy: &RoomBusy) -> gpui::Div {
        let color = if busy.waits {
            AGENT_WAITING
        } else {
            AGENT_WORKING
        };
        let step = self.pulse.elapsed().as_millis() as u64 / 175;
        let sign = if busy.waits {
            icon(UiIcon::ShieldQuestion, 12., color).flex_shrink_0()
        } else {
            crate::native_ui_icons::stepped_spinner(12., step, color)
        };
        let state = self.t(if busy.waits {
            "Waits for Your Answer"
        } else {
            "Working"
        });
        let name = Some(busy.name.clone()).filter(|name| !name.is_empty());
        let label = name.into_iter().chain([state]).collect::<Vec<_>>();
        let time = elapsed(busy.since.as_deref()).filter(|_| !busy.waits);
        let label = std::iter::once(label.join(" · ")).chain(time);
        div()
            .flex()
            .min_w_0()
            .items_center()
            .gap(px(6.))
            .text_xs()
            .text_color(rgb(color))
            .child(sign)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(label.collect::<Vec<_>>().join(" ")),
            )
    }

    /// Above the composer, so a silent Agent does not look like one that got
    /// nothing.
    pub(super) fn room_working(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let busy = self.room_busy();
        if busy.is_empty() {
            return None;
        }
        let marks = busy.into_iter().enumerate().map(|(index, one)| {
            let mark = div()
                .id(gpui::SharedString::from(format!("room-busy-{index}")))
                .max_w_full()
                .min_w_0()
                .child(self.busy_mark(&one));
            let Some((workspace, tab)) = one.place else {
                return mark;
            };
            mark.cursor_pointer()
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(BotChatEvent::OpenWorker {
                        workspace: workspace.clone(),
                        tab: tab.clone(),
                    });
                }))
        });
        let marks = marks.collect::<Vec<_>>();
        Some(column(
            div()
                .w_full()
                .min_w_0()
                .px_2()
                .py(px(2.))
                .flex()
                .flex_wrap()
                .gap_x_3()
                .children(marks),
        ))
    }

    /// What a Bot is saying, below the newest message.
    pub(super) fn room_live_entry(&self, index: usize, cx: &mut Context<Self>) -> gpui::AnyElement {
        let at = index.checked_sub(self.rooms.page.messages.len());
        let Some((said, blocks)) = at.and_then(|at| self.rooms.live.get(at)) else {
            return div().into_any_element();
        };
        let prefix = format!("room-live-{}", said.bot);
        let entry = div()
            .w_full()
            .min_w_0()
            .py(px(6.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(px(6.))
                    .child(icon(UiIcon::Bot, 14., MUTED).flex_shrink_0())
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .child(said.name.clone()),
                    )
                    .child(self.busy_mark(&RoomBusy::default())),
            )
            .when(!blocks.is_empty(), |entry| {
                entry.child(
                    div()
                        .min_w_0()
                        .pl(px(20.))
                        .child(markdown_blocks(self.locale, blocks, &prefix, cx)),
                )
            })
            .when(!said.tool.is_empty(), |entry| {
                entry.child(
                    div()
                        .min_w_0()
                        .pl(px(20.))
                        .truncate()
                        .text_xs()
                        .text_color(rgb(MUTED))
                        .child(said.tool.clone()),
                )
            });
        column(entry).into_any_element()
    }

    /// Whether everything an Agent says appears, or only its answers. An older
    /// Host has no choice.
    pub(super) fn room_replies_menu(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let live = self.rooms.state.as_ref()?.shows_live?;
        let choices = [
            (false, self.t("Final Answers Only")),
            (true, self.t("Show Everything Live")),
        ];
        let owner = cx.entity().downgrade();
        let kind = if live { UiIcon::Activity } else { UiIcon::Text };
        let menu = icon_button(
            "management-room-replies",
            kind,
            self.t("How Replies Appear"),
            live,
        )
        .disabled(self.rooms.busy)
        .dropdown_menu(move |menu, _, _| {
            choices.iter().fold(menu, |menu, (value, label)| {
                let (owner, value) = (owner.clone(), *value);
                menu.item(
                    PopupMenuItem::new(label.clone())
                        .checked(value == live)
                        .on_click(move |_, _, cx| {
                            let _ = owner.update(cx, |panel, cx| {
                                let request = json!({"live":value});
                                panel.change_room(
                                    "setRoomLiveReplies",
                                    request,
                                    NOT_SET,
                                    |_, _, _| {},
                                    cx,
                                );
                            });
                        }),
                )
            })
        });
        Some(menu.into_any_element())
    }
}

#[cfg(test)]
#[test]
fn management_room_time_is_only_shown_when_it_is_known() {
    assert_eq!(elapsed(None), None);
    assert_eq!(elapsed(Some("yesterday")), None);
    let at = |seconds| {
        let at = chrono::Utc::now() + chrono::Duration::seconds(seconds);
        elapsed(Some(&at.to_rfc3339()))
    };
    assert_eq!(at(60), None);
    assert!(at(-5).is_some());
}
