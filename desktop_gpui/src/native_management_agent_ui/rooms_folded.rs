//! What a Bot tells an Agent, as one quiet line until somebody wants to read it.
use super::{
    center_tabs::BotChatEvent,
    rooms_view::{said_start, short_name, LINK},
    transcript_view::column,
    *,
};
use alera_gpui_desktop::{management_bot_schedules::local_time, management_rooms::RoomMessage};

/// The way to the Terminal of a worker, which stands out from the buttons beside
/// it. Without `ground` it does not rival an answer that has none either, and
/// without `labelled` only the icon shows.
pub(super) fn open_button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<gpui::SharedString>,
    ground: bool,
    labelled: bool,
) -> gpui_kit::component::button::Button {
    let label: gpui::SharedString = label.into();
    let button = gpui_kit::component::button::Button::new(id)
        .ghost()
        .xsmall()
        .flex_shrink_0()
        .child(icon(UiIcon::External, 12., LINK));
    let button = if ground { button.bg(gpui::rgba((LINK << 8) | 0x29)) } else { button };
    match labelled {
        true => button.child(div().text_color(rgb(LINK)).child(label)),
        false => button.tooltip(label),
    }
}

impl NativeManagementPanel {
    pub(super) fn is_folded(&self, message: &RoomMessage) -> bool {
        message.tells_agent() && !self.rooms.unfolded.contains(&message.id)
    }

    pub(super) fn toggle_folded(&mut self, id: &str, cx: &mut Context<Self>) {
        self.resize_entry(id);
        if !self.rooms.unfolded.remove(id) {
            self.rooms.unfolded.insert(id.to_owned());
        }
        cx.notify();
    }

    /// Folds an open one again.
    pub(super) fn fold_button(
        &self,
        message: &RoomMessage,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::component::button::Button> {
        let id = message.id.clone();
        let button = gpui::SharedString::from(format!("room-fold-{id}"));
        message.tells_agent().then(|| {
            icon_button(button, UiIcon::ChevronDown, self.t("Hide Message"), false)
                .xsmall()
                .on_click(cx.listener(move |panel, _, _, cx| panel.toggle_folded(&id, cx)))
        })
    }

    pub(super) fn folded_entry(
        &self,
        message: &RoomMessage,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let id = message.id.clone();
        let part = |part: &str| gpui::SharedString::from(format!("room-told-{part}-{id}"));
        let name = message.target.as_ref().map(|target| target.name.clone());
        let (busy, state) = self.room_progress(message);
        let trouble = match message.delivery.as_deref() {
            Some("failed") => Some(AGENT_BLOCKED),
            _ if matches!(
                state,
                Some(
                    "State Unknown"
                        | "Not Finished"
                        | "It Is Not Known Whether It Arrived"
                        | "Asking the Other Computer…"
                )
            ) =>
            {
                Some(AGENT_WAITING)
            }
            _ => None,
        };
        let state = state.map(|label| {
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap_1()
                .text_color(rgb(trouble.unwrap_or(MUTED)))
                .children(trouble.map(|color| icon(UiIcon::Warning, 12., color)))
                .child(self.t(label))
        });
        let open = self.worker_link(message).map(|(workspace, tab)| {
            let labelled = !self.rooms.narrow.get();
            open_button(part("open"), self.t("Open Agent"), false, labelled)
                .on_click(cx.listener(move |_, _, _, cx| {
                    // The line below it would open as well.
                    cx.stop_propagation();
                    cx.emit(BotChatEvent::OpenWorker {
                        workspace: workspace.clone(),
                        tab: tab.clone(),
                    });
                }))
        });
        let narrow = self.rooms.narrow.get();
        let name = name.map(|name| match narrow {
            true => short_name(&name).to_owned(),
            false => name,
        });
        // The work of the Agent says more than how the message starts.
        let page = self.rooms.page_with(&message.id);
        let work = message.target.as_ref().filter(|target| !target.bot);
        let work = work.and_then(|target| page.workers.get(&target.id));
        let title = message.work_title.as_ref().or(work.map(|work| &work.title));
        let start = title.filter(|title| !title.is_empty()).cloned();
        let start = start.unwrap_or_else(|| {
            let words = super::rooms_close_question::host_words(self.locale, &message.text);
            said_start(&words)
        });
        let label = self.t("Show Message");
        let toggled = id.clone();
        let line = div()
            .id(part("line"))
            .w_full()
            .min_w_0()
            .h(px(24.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded_md()
            .cursor_pointer()
            .text_xs()
            .text_color(rgb(MUTED))
            .hover(|line| line.bg(rgb(ELEVATED)))
            .role(gpui::Role::Button)
            .aria_label(label.clone())
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
            })
            .on_click(cx.listener(move |panel, _, _, cx| panel.toggle_folded(&toggled, cx)))
            .child(icon(UiIcon::ArrowRight, 14., MUTED).flex_shrink_0())
            .children(name.map(|name| {
                let name = div().flex_shrink_0().max_w(gpui::relative(0.3)).truncate().child(name);
                name.font_weight(gpui::FontWeight::MEDIUM)
            }))
            .child(div().flex_1().min_w_0().truncate().child(start))
            .children(busy.as_ref().map(|busy| match narrow {
                true => self.busy_time(busy),
                false => self.busy_mark(busy).flex_shrink_0(),
            }))
            .children(state)
            .children((!narrow || busy.is_none()).then(|| {
                let when = local_time(message.created_at.as_deref()).unwrap_or_default();
                div().flex_shrink_0().child(when)
            }))
            .children(open)
            .child(icon(UiIcon::ChevronRight, 14., MUTED).flex_shrink_0());
        let mut entry = div().w_full().min_w_0().flex().flex_col().child(line);
        if trouble.is_some() || message.problem.is_some() {
            let problem = message.problem.as_ref();
            let problem = problem.map(|problem| {
                let color = rgb(trouble.unwrap_or(MUTED));
                div().min_w_0().text_xs().text_color(color).child(self.problem_text(problem))
            });
            let actions = self.room_actions(message, false, cx);
            entry = entry.child(
                div()
                    .min_w_0()
                    .pl(px(20.))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .children(problem)
                    .children(actions),
            );
        }
        column(self.with_menu(message, entry, false, cx)).into_any_element()
    }
}
