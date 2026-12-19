use super::*;
use alera_gpui_desktop::execution_plans::{
    DraftComparison, PlanCounts, PlanListing, PlanState, PlanStatus, PlansScope, PlansSnapshot,
    StallPolicy,
};

impl Workbench {
    fn execution_plans_scope(&self) -> Option<PlansScope> {
        let mut matches = self
            .runtime_catalog
            .as_ref()?
            .workspaces
            .iter()
            .filter(|workspace| workspace.path == self.model.root() && !workspace.is_archived);
        let workspace = matches.next()?;
        if matches.next().is_some() {
            return None;
        }
        Some(PlansScope {
            generation: self.workspace_generation,
            workspace: workspace.id.clone(),
        })
    }

    fn load_execution_plans(&mut self, include_stages: bool, cx: &mut Context<Self>) {
        let scope = self.execution_plans_scope();
        let request = self.execution_plans.start(scope, include_stages);
        cx.notify();
        let Some(request) = request else {
            return;
        };
        let bridge = self.runtime_bridge.clone();
        cx.spawn(async move |owner, cx| {
            let workspace = request.scope.workspace.clone();
            let result = cx
                .background_spawn(async move {
                    let relay = bridge?.management_relay();
                    if !include_stages {
                        let response = relay
                            .request("executionPlans", serde_json::json!({"workspace":workspace}))
                            .ok()?;
                        return PlanCounts::parse(response, &workspace).map(PlansSnapshot::Legacy);
                    }
                    // This path is only entered after the user opens stage review.
                    if let Ok(response) = relay.request(
                        "executionPlans",
                        serde_json::json!({"workspace": workspace, "includeReview": true}),
                    ) {
                        return PlanListing::parse(response, &workspace).map(PlansSnapshot::Stages);
                    }
                    match relay.request(
                        "executionPlans",
                        serde_json::json!({"workspace": workspace, "includeStages": true}),
                    ) {
                        Ok(response) => {
                            PlanListing::parse(response, &workspace).map(PlansSnapshot::Stages)
                        }
                        Err(_) => {
                            let response = relay
                                .request(
                                    "executionPlans",
                                    serde_json::json!({"workspace": workspace}),
                                )
                                .ok()?;
                            PlanCounts::parse(response, &workspace).map(PlansSnapshot::Legacy)
                        }
                    }
                })
                .await;
            let _ = owner.update(cx, |view, cx| {
                let scope = view.execution_plans_scope();
                if view
                    .execution_plans
                    .finish(&request, scope.as_ref(), result)
                {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn execution_plans_chip(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        div()
            .id("execution-plans-chip")
            .text_xs()
            .px_1()
            .cursor_pointer()
            .whitespace_nowrap()
            .child(tr(self.settings_menu_locale, "Execution Plans"))
            .on_click(cx.listener(|view, _, _, cx| {
                if view.execution_plans.is_open() {
                    view.execution_plans.close();
                    cx.notify();
                } else {
                    view.monitor.open = false;
                    view.load_execution_plans(false, cx);
                }
            }))
            .into_any_element()
    }

    pub(super) fn execution_plans_panel(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let scope = self.execution_plans_scope();
        let state = self.execution_plans.visible(scope.as_ref());
        let comparison = self.execution_plans.comparison(scope.as_ref());
        let can_compare = self.execution_plans.selected(scope.as_ref()).is_some_and(|(_, index)| {
            matches!(state, Some(PlanState::Loaded(PlansSnapshot::Stages(list))) if list.plans[index].review.is_some())
        });
        let mut panel = div()
            .id("execution-plans-panel")
            .absolute()
            .right(px(8.))
            .bottom(px(STATUS_BAR_HEIGHT + 8.))
            .w(px(
                (f32::from(window.viewport_size().width) - 16.).clamp(1., 410.)
            ))
            .p_3()
            .bg(rgb(PANEL))
            .border_1()
            .border_color(rgb(BORDER_ACTIVE))
            .rounded_md()
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .text_color(rgb(TEXT))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .child(tr(locale, "Execution Plans (read-only)")),
                    )
                    .child(
                        native_components::compact_action(
                            "execution-plans-refresh",
                            tr(locale, if can_compare { "Check draft for changes" } else { "Refresh" }),
                            scope.is_some() && !matches!(state, Some(PlanState::Loading)),
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.load_execution_plans(view.execution_plans.wants_stages(), cx)
                        })),
                    )
                    .child(
                        icon_button(
                            "execution-plans-close",
                            UiIcon::Close,
                            tr(locale, "Close"),
                            false,
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.execution_plans.close();
                            cx.notify();
                        })),
                    ),
            );
        if matches!(state, Some(PlanState::Loaded(PlansSnapshot::Legacy(counts))) if !counts.is_empty())
            && !self.execution_plans.wants_stages()
        {
            panel = panel.child(
                native_components::compact_action("execution-stage-open",tr(locale,"Review stage details"),true)
                    .on_click(cx.listener(|view, _, _, cx| {
                        let current = view.execution_plans_scope();
                        if matches!(view.execution_plans.visible(current.as_ref()), Some(PlanState::Loaded(PlansSnapshot::Legacy(counts))) if !counts.is_empty())
                            && !view.execution_plans.wants_stages()
                        {
                            view.load_execution_plans(true, cx);
                        }
                    }))
            );
        } else if self.execution_plans.wants_stages() && matches!(state, Some(PlanState::Loaded(_)))
        {
            panel = panel.child(
                native_components::compact_action(
                    "execution-stage-back",
                    tr(locale, "Back to plan counts"),
                    true,
                )
                .on_click(cx.listener(|view, _, _, cx| {
                    let current = view.execution_plans_scope();
                    if view.execution_plans.wants_stages()
                        && matches!(
                            view.execution_plans.visible(current.as_ref()),
                            Some(PlanState::Loaded(_))
                        )
                    {
                        view.load_execution_plans(false, cx);
                    }
                })),
            );
        }
        if let Some(comparison) = comparison {
            let label = match comparison {
                DraftComparison::Unchanged => "The selected draft matched the previous check.",
                DraftComparison::Changed => "The selected draft changed since the previous check.",
                DraftComparison::Unavailable => "The previous draft could not be verified.",
            };
            panel = panel.child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale, label)));
        }
        let label = match state {
            Some(PlanState::Loading) => Some("Reading execution plans…"),
            Some(PlanState::Unavailable) => {
                Some("Execution plans are unavailable from the local Host.")
            }
            Some(PlanState::Unregistered) | None if scope.is_none() => {
                Some("Open a registered workspace to see its execution plans.")
            }
            Some(PlanState::Loaded(PlansSnapshot::Legacy(counts))) if counts.is_empty() => {
                Some("No execution plans in this workspace.")
            }
            Some(PlanState::Loaded(PlansSnapshot::Legacy(counts))) => {
                for (key, count) in [
                    ("Draft plans", counts.draft),
                    ("Approved plans", counts.approved),
                    ("Rejected plans", counts.rejected),
                ] {
                    panel = panel.child(
                        div()
                            .flex()
                            .justify_between()
                            .gap_2()
                            .child(tr(locale, key))
                            .child(count.to_string()),
                    );
                }
                if self.execution_plans.wants_stages() {
                    panel =
                        panel.child(tr(locale, "Stage details are unavailable from this Host."));
                }
                None
            }
            Some(PlanState::Loaded(PlansSnapshot::Stages(list))) => {
                if let Some((ticket, index)) = self.execution_plans.selected(scope.as_ref()) {
                    let plan = &list.plans[index];
                    let status = match plan.status {
                        PlanStatus::Draft => "Draft",
                        PlanStatus::Approved => "Approved",
                        PlanStatus::Rejected => "Rejected",
                    };
                    let current = format!("{} / {}", index + 1, list.plans.len());
                    let step = move |to: usize, view: &mut Self, cx: &mut Context<Self>| {
                        let scope = view.execution_plans_scope();
                        if view
                            .execution_plans
                            .select(scope.as_ref(), ticket, index, to)
                        {
                            cx.notify();
                        }
                    };
                    panel = panel
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    native_components::compact_action(
                                        "execution-plan-previous",
                                        tr(locale, "Previous plan"),
                                        index > 0,
                                    )
                                    .on_click(cx.listener(
                                        move |view, _, _, cx| {
                                            if let Some(to) = index.checked_sub(1) {
                                                step(to, view, cx);
                                            }
                                        },
                                    )),
                                )
                                .child(current)
                                .child(
                                    native_components::compact_action(
                                        "execution-plan-next",
                                        tr(locale, "Next plan"),
                                        index + 1 < list.plans.len(),
                                    )
                                    .on_click(
                                        cx.listener(move |view, _, _, cx| {
                                            step(index + 1, view, cx)
                                        }),
                                    ),
                                ),
                        )
                        .child(tr(locale, status));
                    if let Some(marker) = &plan.review {
                        panel = panel
                            .child(format!("{}: {}", tr(locale, "Local draft reference"), &marker.reference[..12]))
                            .child(div().text_xs().text_color(rgb(MUTED)).child(
                                tr(locale, "Plan names and profiles are hidden. This view cannot approve a draft.")
                            ));
                    }
                    if list.has_more {
                        panel = panel.child(tr(locale, "Only the 24 most recent plans are shown."));
                    }
                    if let Some(detail) = &plan.detail {
                        let stall = match detail.stall_policy {
                            StallPolicy::Ask => "Ask when stalled",
                            StallPolicy::AutoFailover => "Use fallback when stalled",
                            StallPolicy::Wait => "Wait when stalled",
                        };
                        panel = panel.child(tr(locale, stall));
                        let mut rows = div()
                            .id("execution-plan-stages")
                            .max_h(px(160.))
                            .overflow_y_scroll();
                        for (i, stage) in detail.stages.iter().enumerate() {
                            rows = rows.child(
                                div()
                                    .flex()
                                    .justify_between()
                                    .gap_2()
                                    .child(format!("{} {}", tr(locale, "Stage"), i + 1))
                                    .child(format!(
                                        "{}: {}",
                                        tr(locale, "Fallback profiles"),
                                        stage.fallback_count
                                    )),
                            );
                        }
                        panel = panel.child(rows);
                    } else {
                        panel =
                            panel.child(tr(locale, "Stage details are unavailable for this plan."));
                    }
                    None
                } else {
                    Some("No execution plans in this workspace.")
                }
            }
            _ => Some("Refresh to review the current workspace."),
        };
        if let Some(label) = label {
            panel = panel.child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(tr(locale, label)),
            );
        }
        panel.into_any_element()
    }
}
