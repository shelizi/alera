//! Connections that wait for the user, and the review before one is confirmed.
use super::settings_ui::{choices, fill, line, local_time, note_line, sized};
use super::*;
use crate::native_settings_resource_layout::{confirm_settings_action, field};
use crate::native_settings_row::{setting_dropdown, setting_group};
use alera_gpui_desktop::external_agents_model::{ExternalAccess, PendingGrant, PASSWORD_WARNING};
use alera_gpui_desktop::visual_tokens::AGENT_WAITING;
use gpui_kit::component::Disableable as _;

impl Workbench {
    pub(super) fn render_external_pending(
        &self,
        access: &ExternalAccess,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let locale = self.settings_menu_locale;
        let mut rows = Vec::new();
        if access.pending.is_empty() {
            rows.push(line(
                tr(locale, "No connection is waiting."),
                Vec::new(),
                Vec::new(),
            ));
        }
        for grant in &access.pending {
            rows.push(self.render_external_grant(grant, cx));
            let reviewed = self
                .external_agents_ui
                .review
                .as_ref()
                .is_some_and(|review| review.grant_id == grant.grant_id);
            if reviewed {
                rows.push(self.render_external_review(access, grant, cx));
            }
        }
        setting_group(tr(locale, "Waiting For Confirmation"), "", rows)
    }

    fn render_external_grant(
        &self,
        grant: &PendingGrant,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let busy = self.external_agents_ui.busy;
        let mut notes = vec![(
            fill(
                locale,
                "First seen {time}",
                &[("time", &local_time(locale, grant.first_seen_at.as_deref()))],
            ),
            MUTED,
        )];
        if grant.wants_write {
            notes.push((tr(locale, "It asks to change files."), MUTED));
        }
        let refused = grant.grant_id.clone();
        let reviewed = grant.grant_id.clone();
        let refuse = native_components::action_button(
            format!("external-refuse-{}", grant.grant_id),
            tr(locale, "Refuse"),
            false,
            false,
        )
        .disabled(busy)
        .on_click(cx.listener(move |view, _, window, cx| {
            let locale = view.settings_menu_locale;
            let grant_id = refused.clone();
            confirm_settings_action(
                tr(locale, "Refuse Connection?"),
                tr(locale, "This connection cannot be used any more. To try again, connect again from the other service."),
                tr(locale, "Refuse"),
                tr(locale, "Cancel"),
                true,
                move |view, _, cx| view.revoke_external_grant(&grant_id, cx),
                window,
                cx,
            );
        }))
        .into_any_element();
        let review = native_components::action_button(
            format!("external-review-{}", grant.grant_id),
            tr(locale, "Review"),
            true,
            false,
        )
        .disabled(busy)
        .on_click(cx.listener(move |view, _, _, cx| view.start_external_review(&reviewed, cx)))
        .into_any_element();
        line(grant.client_name.clone(), notes, vec![refuse, review])
    }

    fn render_external_review(
        &self,
        access: &ExternalAccess,
        grant: &PendingGrant,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let state = &self.external_agents_ui;
        let Some(review) = state.review.as_ref() else {
            return div().into_any_element();
        };
        let mut agents = vec![(String::new(), tr(locale, "New External Agent").into())];
        agents.extend(
            access
                .agents
                .iter()
                .filter(|agent| !agent.revoked)
                .map(|agent| (agent.agent_id.clone(), agent.display_name.clone().into())),
        );
        let permission = choices(
            locale,
            &[("read", "Read Only"), ("write", "Read And Write")],
        );
        let existing = !review.agent_id.is_empty();
        let ready = existing || !state.name_input.read(cx).query().trim().is_empty();
        let connect_as = setting_dropdown(
            "external-grant-agent",
            &review.agent_id,
            agents,
            true,
            cx.listener(|view, value: &str, _, cx| {
                let writes = view
                    .external_agents_ui
                    .access
                    .as_ref()
                    .is_some_and(|access| {
                        access
                            .agents
                            .iter()
                            .any(|agent| agent.agent_id == value && agent.can_write)
                    });
                // An existing Agent keeps what it may do.
                if let Some(review) = view.external_agents_ui.review.as_mut() {
                    review.agent_id = value.to_owned();
                    review.can_write = writes;
                    cx.notify();
                }
            }),
        );
        let access_choice = setting_dropdown(
            "external-grant-access",
            if review.can_write { "write" } else { "read" },
            permission,
            true,
            cx.listener(|view, value: &str, _, cx| {
                if let Some(review) = view.external_agents_ui.review.as_mut() {
                    review.can_write = value == "write";
                    cx.notify();
                }
            }),
        );
        let mut panel = div()
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .bg(rgb(TOOLBAR))
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(TEXT))
                    .child(tr(locale, "Confirm Connection")),
            )
            .child(note_line(
                fill(
                    locale,
                    "\"{name}\" will be able to read the projects you shared. Only confirm a connection you started yourself.",
                    &[("name", &grant.client_name)],
                ),
                MUTED,
            ))
            .child(note_line(tr(locale, "Connect As"), MUTED))
            .child(sized(260., connect_as));
        panel = if existing {
            panel.child(note_line(
                tr(
                    locale,
                    "Its earlier connection stops working right away. Work and messages are kept.",
                ),
                MUTED,
            ))
        } else {
            panel
                .child(note_line(tr(locale, "Name"), MUTED))
                .child(div().w(px(260.)).child(field(&state.name_input)))
        };
        panel = panel
            .child(note_line(tr(locale, "Permission"), MUTED))
            .child(sized(260., access_choice));
        if review.can_write {
            panel = panel
                .child(note_line(tr(locale, PASSWORD_WARNING), AGENT_WAITING))
                .child(note_line(
                    tr(locale, "Running commands stays off until you also allow it for this Agent and for a project."),
                    MUTED,
                ));
        }
        panel
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        native_components::action_button(
                            "external-review-cancel",
                            tr(locale, "Cancel"),
                            false,
                            false,
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.external_agents_ui.review = None;
                            cx.notify();
                        })),
                    )
                    .child(
                        native_components::action_button(
                            "external-review-confirm",
                            tr(locale, "Confirm Connection"),
                            true,
                            false,
                        )
                        .disabled(!ready || state.busy)
                        .on_click(cx.listener(|view, _, _, cx| view.confirm_external_review(cx))),
                    ),
            )
            .into_any_element()
    }
}
