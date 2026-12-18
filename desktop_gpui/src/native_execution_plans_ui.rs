use super::*;
use alera_gpui_desktop::execution_plans::{PlanCounts, PlanState, PlansScope};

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

    fn load_execution_plans(&mut self, cx: &mut Context<Self>) {
        let scope = self.execution_plans_scope();
        let request = self.execution_plans.start(scope);
        cx.notify();
        let Some(request) = request else {
            return;
        };
        let bridge = self.runtime_bridge.clone();
        cx.spawn(async move |owner, cx| {
            let workspace = request.scope.workspace.clone();
            let result = cx
                .background_spawn(async move {
                    let response = bridge?
                        .management_relay()
                        .request(
                            "executionPlans",
                            serde_json::json!({"workspace": workspace}),
                        )
                        .ok()?;
                    PlanCounts::parse(response, &workspace)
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
                    view.load_execution_plans(cx);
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
                            tr(locale, "Refresh"),
                            scope.is_some() && !matches!(state, Some(PlanState::Loading)),
                        )
                        .on_click(cx.listener(|view, _, _, cx| view.load_execution_plans(cx))),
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
        let label = match state {
            Some(PlanState::Loading) => Some("Reading execution plans…"),
            Some(PlanState::Unavailable) => {
                Some("Execution plans are unavailable from the local Host.")
            }
            Some(PlanState::Unregistered) | None if scope.is_none() => {
                Some("Open a registered workspace to see its execution plans.")
            }
            Some(PlanState::Loaded(counts)) if counts.is_empty() => {
                Some("No execution plans in this workspace.")
            }
            Some(PlanState::Loaded(counts)) => {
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
                None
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
