//! Shared Bot profiles in the Workbench Projects sidebar.
use super::*;

#[derive(Default, PartialEq, Eq)]
pub(in crate::native_management_agent_ui) struct ProjectsBotsSnapshot {
    ready: bool,
    locked: bool,
    error: Option<&'static str>,
    rows: Vec<ProjectsBotRow>,
}

#[derive(PartialEq, Eq)]
struct ProjectsBotRow {
    id: String,
    name: String,
    selected: bool,
}

impl NativeManagementPanel {
    pub(in crate::native_management_agent_ui) fn prime_projects_bots(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        self.refresh_bots(cx);
    }

    pub(in crate::native_management_agent_ui) fn projects_bots_snapshot(
        &self,
    ) -> ProjectsBotsSnapshot {
        let owned = self.current_bots_owner();
        let ready = owned && self.bots.ready;
        let locked = !ready
            || self.busy
            || self.pending_send.is_some()
            || self.bots.busy
            || self.bots.creation.is_some()
            || self.bots.editor.is_some()
            || self.bots.picker.is_some();
        let rows = if owned {
            self.bots
                .profiles
                .iter()
                .filter(|bot| !bot.archived)
                .map(|bot| ProjectsBotRow {
                    id: bot.id.clone(),
                    name: bot.name.clone(),
                    selected: self.bots.selected_bot.as_deref() == Some(bot.id.as_str()),
                })
                .collect()
        } else {
            Vec::new()
        };
        ProjectsBotsSnapshot {
            ready,
            locked,
            error: self.bots.error,
            rows,
        }
    }

    pub(super) fn open_projects_sidebar_bot(&mut self, id: Option<&str>, cx: &mut Context<Self>) {
        let snapshot = self.projects_bots_snapshot();
        if snapshot.locked || id.is_some_and(|id| !snapshot.rows.iter().any(|bot| bot.id == id)) {
            return;
        }

        // Use the existing dock and exact Bot policy, not the general session chooser.
        if !self.open || self.mode != Mode::Bots {
            self.open = true;
            self.epoch = self.epoch.wrapping_add(1);
            self.mode = Mode::Bots;
        }
        if let Some(id) = id {
            self.select_bot_row(id, true, cx);
        } else {
            self.begin_bot_edit(None, cx);
        }
        cx.notify();
    }
}

impl Workbench {
    pub(crate) fn render_projects_bots(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let panel = self.management_panel.as_ref();
        let expected = panel.map(|panel| panel.entity_id());
        let locale = self.settings_menu_locale;
        let snapshot = panel
            .map(|panel| panel.read(cx).projects_bots_snapshot())
            .unwrap_or(ProjectsBotsSnapshot {
                locked: true,
                ..Default::default()
            });
        let can_add = expected.is_some() && !snapshot.locked;
        let mut rows = div()
            .id("projects-bots-rows")
            .flex()
            .flex_col()
            .min_h_0()
            .max_h(px(132.))
            .overflow_y_scroll();
        let empty = snapshot.rows.is_empty();
        for bot in snapshot.rows {
            let id = bot.id;
            rows = rows.child(
                div()
                    .id(format!("projects-bot-row-{id}"))
                    .min_w_0()
                    .overflow_hidden()
                    .rounded_md()
                    .when(bot.selected, |row| row.bg(rgb(ACTIVE)))
                    .child(
                        Button::new(format!("projects-bot-open-{id}"))
                            .small()
                            .ghost()
                            .child(icon(UiIcon::Bot, 14., TEXT))
                            .child(div().min_w_0().truncate().child(bot.name))
                            .disabled(snapshot.locked)
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.activate_projects_bots(expected, Some(&id), cx);
                            })),
                    ),
            );
        }
        let hint = snapshot
            .error
            .or_else(|| (snapshot.ready && empty).then_some("No active Bots."));
        if let Some(hint) = hint {
            rows = rows.child(
                div()
                    .px_1()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(bot_text(locale, hint)),
            );
        }
        let add_label = if expected.is_some() {
            bot_text(locale, "New Bot")
        } else {
            bot_text(locale, "A running Runtime Host is required.")
        };
        div()
            .id("projects-bots-section")
            .flex()
            .flex_col()
            .flex_shrink_0()
            .pb_1()
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .h(px(28.))
                    .px_1()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .flex_1()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(bot_text(locale, "Bots")),
                    )
                    .child(
                        icon_button("projects-bots-add", UiIcon::Add, &add_label, false)
                            .disabled(!can_add)
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.activate_projects_bots(expected, None, cx);
                            })),
                    ),
            )
            .child(rows)
            .into_any_element()
    }

    fn activate_projects_bots(
        &mut self,
        expected: Option<gpui::EntityId>,
        id: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        // A delayed event from the old sidebar may not target the new Host.
        let Some(panel) = self.management_panel.clone() else {
            return;
        };
        if Some(panel.entity_id()) != expected
            || !self
                .runtime_bridge
                .as_ref()
                .is_some_and(|bridge| bridge.owns_management_relay(&panel.read(cx).relay))
        {
            return;
        }
        panel.update(cx, |panel, cx| panel.open_projects_sidebar_bot(id, cx));
        cx.notify();
    }
}
