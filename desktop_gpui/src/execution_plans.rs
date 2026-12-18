//! Read-only, versioned execution-policy counts for an exact workspace.
use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlansScope {
    pub generation: u64,
    pub workspace: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlansRequest {
    pub scope: PlansScope,
    ticket: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanCounts {
    kind: String,
    workspace: String,
    pub draft: u64,
    pub approved: u64,
    pub rejected: u64,
}

impl PlanCounts {
    pub fn parse(value: serde_json::Value, workspace: &str) -> Option<Self> {
        let counts: Self = serde_json::from_value(value).ok()?;
        (counts.kind == "nativeExecutionPlansV1" && counts.workspace == workspace).then_some(counts)
    }

    pub fn is_empty(&self) -> bool {
        self.draft == 0 && self.approved == 0 && self.rejected == 0
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub enum PlanState {
    #[default]
    Closed,
    Unregistered,
    Loading,
    Unavailable,
    Loaded(PlanCounts),
}

#[derive(Debug, Default)]
pub struct ExecutionPlansPanel {
    ticket: u64,
    scope: Option<PlansScope>,
    state: PlanState,
}

impl ExecutionPlansPanel {
    pub fn is_open(&self) -> bool {
        self.state != PlanState::Closed
    }

    pub fn start(&mut self, scope: Option<PlansScope>) -> Option<PlansRequest> {
        self.ticket = self.ticket.wrapping_add(1);
        self.scope = scope.clone();
        let Some(scope) = scope else {
            self.state = PlanState::Unregistered;
            return None;
        };
        self.state = PlanState::Loading;
        Some(PlansRequest {
            scope,
            ticket: self.ticket,
        })
    }

    pub fn close(&mut self) {
        self.ticket = self.ticket.wrapping_add(1);
        self.scope = None;
        self.state = PlanState::Closed;
    }

    pub fn finish(
        &mut self,
        request: &PlansRequest,
        current: Option<&PlansScope>,
        result: Option<PlanCounts>,
    ) -> bool {
        if self.state != PlanState::Loading
            || request.ticket != self.ticket
            || self.scope.as_ref() != Some(&request.scope)
            || current != Some(&request.scope)
        {
            return false;
        }
        self.state = result
            .filter(|counts| counts.workspace == request.scope.workspace)
            .map(PlanState::Loaded)
            .unwrap_or(PlanState::Unavailable);
        true
    }

    pub fn visible(&self, current: Option<&PlansScope>) -> Option<&PlanState> {
        (self.is_open() && self.scope.as_ref() == current).then_some(&self.state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn sample(ws: &str) -> serde_json::Value {
        json!({"kind":"nativeExecutionPlansV1","workspace":ws,"draft":2,"approved":1,"rejected":0})
    }
    #[test]
    fn accepts_only_exact_workspace_and_aggregate() {
        assert!(PlanCounts::parse(sample("one"), "one").is_some());
        assert!(PlanCounts::parse(sample("one"), "two").is_none());
        assert!(PlanCounts::parse(json!({"kind":"runs","items":[]}), "one").is_none());
        let mut private = sample("one");
        private["policy"] = json!({"command": "example"});
        assert!(PlanCounts::parse(private, "one").is_none());
        assert!(PlanCounts::parse(json!({"kind":"nativeExecutionPlansV1","workspace":"one","draft":0,"approved":0,"rejected":0}),"one").unwrap().is_empty());
    }
    #[test]
    fn ignores_switched_workspace_close_reopen_and_old_refresh() {
        let a = PlansScope {
            generation: 1,
            workspace: "one".into(),
        };
        let b = PlansScope {
            generation: 2,
            workspace: "one".into(),
        };
        let mut panel = ExecutionPlansPanel::default();
        let first = panel.start(Some(a.clone())).unwrap();
        assert!(!panel.finish(&first, Some(&b), None));
        assert!(panel.visible(Some(&b)).is_none());
        panel.close();
        let second = panel.start(Some(a.clone())).unwrap();
        let third = panel.start(Some(a.clone())).unwrap();
        assert!(!panel.finish(&first, Some(&a), None));
        assert!(!panel.finish(&second, Some(&a), None));
        assert!(panel.finish(&third, Some(&a), PlanCounts::parse(sample("one"), "one")));
        assert!(matches!(
            panel.visible(Some(&a)),
            Some(PlanState::Loaded(_))
        ));
        let retry = panel.start(Some(a.clone())).unwrap();
        assert!(panel.finish(&retry, Some(&a), None));
        assert_eq!(panel.visible(Some(&a)), Some(&PlanState::Unavailable));
        assert!(panel.start(None).is_none());
        assert_eq!(panel.visible(None), Some(&PlanState::Unregistered));
    }

    #[test]
    fn localized_summary_labels_are_present() {
        use crate::native_i18n::{tr, UiLocale};
        for source in [
            "Refresh to review the current workspace.",
            "Execution Plans",
            "Execution Plans (read-only)",
            "Reading execution plans…",
            "Open a registered workspace to see its execution plans.",
            "Execution plans are unavailable from the local Host.",
            "No execution plans in this workspace.",
            "Draft plans",
            "Approved plans",
            "Rejected plans",
        ] {
            for locale in [
                UiLocale::TraditionalChinese,
                UiLocale::SimplifiedChinese,
                UiLocale::Japanese,
            ] {
                assert_ne!(tr(locale, source), source);
            }
        }
    }
}
