//! Read-only, versioned execution-policy views for an exact workspace.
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
    baseline: Option<DraftMarker>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftComparison {
    Unchanged,
    Changed,
    Unavailable,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlanStatus {
    Draft,
    Approved,
    Rejected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StallPolicy {
    Ask,
    AutoFailover,
    Wait,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StageRow {
    pub fallback_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StageDetail {
    pub stall_policy: StallPolicy,
    pub stages: Vec<StageRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanRow {
    pub status: PlanStatus,
    pub detail: Option<StageDetail>,
    pub review: Option<DraftMarker>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DraftMarker {
    pub reference: String,
    content_version: String,
}

impl DraftMarker {
    fn valid(&self) -> bool {
        [&self.reference, &self.content_version].into_iter().all(|id| {
            id.len() == 32 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanListing {
    kind: String,
    workspace: String,
    pub plans: Vec<PlanRow>,
    pub has_more: bool,
}

impl PlanListing {
    pub fn parse(value: serde_json::Value, workspace: &str) -> Option<Self> {
        let listing: Self = serde_json::from_value(value).ok()?;
        let v3 = listing.kind == "nativeExecutionPlansV3";
        let mut references = std::collections::HashSet::new();
        ((v3 || listing.kind == "nativeExecutionPlansV2")
            && listing.workspace == workspace
            && listing.plans.len() <= 24
            && (!listing.has_more || listing.plans.len() == 24)
            && listing.plans.iter().all(|plan| {
                plan.review.as_ref().is_none_or(|marker| {
                    v3 && plan.status == PlanStatus::Draft && plan.detail.is_some()
                        && marker.valid() && references.insert(&marker.reference)
                }) && plan.detail.as_ref().is_none_or(|detail| {
                    (1..=32).contains(&detail.stages.len())
                        && detail
                            .stages
                            .iter()
                            .all(|stage| stage.fallback_count <= 32768)
                })
            }))
        .then_some(listing)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum PlansSnapshot {
    Legacy(PlanCounts),
    Stages(PlanListing),
}

impl PlansSnapshot {
    fn workspace(&self) -> &str {
        match self {
            Self::Legacy(counts) => &counts.workspace,
            Self::Stages(listing) => &listing.workspace,
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub enum PlanState {
    #[default]
    Closed,
    Unregistered,
    Loading,
    Unavailable,
    Loaded(PlansSnapshot),
}

#[derive(Debug, Default)]
pub struct ExecutionPlansPanel {
    ticket: u64,
    scope: Option<PlansScope>,
    state: PlanState,
    selection: usize,
    wants_stages: bool,
    comparison: Option<DraftComparison>,
}

impl ExecutionPlansPanel {
    pub fn is_open(&self) -> bool {
        self.state != PlanState::Closed
    }

    pub fn start(&mut self, scope: Option<PlansScope>, wants_stages: bool) -> Option<PlansRequest> {
        let baseline = if wants_stages {
            match self.visible(scope.as_ref()) {
                Some(PlanState::Loaded(PlansSnapshot::Stages(list))) =>
                    list.plans.get(self.selection).and_then(|row| row.review.clone()),
                _ => None,
            }
        } else {
            None
        };
        self.wants_stages = wants_stages;
        self.comparison = None;
        self.ticket = self.ticket.wrapping_add(1);
        self.scope = scope.clone();
        self.selection = 0;
        let Some(scope) = scope else {
            self.state = PlanState::Unregistered;
            return None;
        };
        self.state = PlanState::Loading;
        Some(PlansRequest {
            scope,
            ticket: self.ticket,
            baseline,
        })
    }

    pub fn wants_stages(&self) -> bool {
        self.wants_stages
    }

    pub fn close(&mut self) {
        self.ticket = self.ticket.wrapping_add(1);
        self.scope = None;
        self.selection = 0;
        self.state = PlanState::Closed;
        self.comparison = None;
    }

    pub fn finish(
        &mut self,
        request: &PlansRequest,
        current: Option<&PlansScope>,
        result: Option<PlansSnapshot>,
    ) -> bool {
        if self.state != PlanState::Loading
            || request.ticket != self.ticket
            || self.scope.as_ref() != Some(&request.scope)
            || current != Some(&request.scope)
        {
            return false;
        }
        let result = result.filter(|counts| counts.workspace() == request.scope.workspace);
        if let Some(baseline) = &request.baseline {
            let exact = match &result {
                Some(PlansSnapshot::Stages(list)) => list.plans.iter().enumerate().find_map(|(i, row)| {
                    let marker = row.review.as_ref()?;
                    (marker.reference == baseline.reference).then_some((i, marker))
                }),
                _ => None,
            };
            self.comparison = Some(match exact {
                Some((i, marker)) => {
                    self.selection = i;
                    if marker.content_version == baseline.content_version {
                        DraftComparison::Unchanged
                    } else {
                        DraftComparison::Changed
                    }
                }
                None => DraftComparison::Unavailable,
            });
        }
        self.state = result.map(PlanState::Loaded).unwrap_or(PlanState::Unavailable);
        true
    }

    pub fn comparison(&self, scope: Option<&PlansScope>) -> Option<DraftComparison> {
        self.visible(scope)?;
        self.comparison
    }

    pub fn selected(&self, current: Option<&PlansScope>) -> Option<(u64, usize)> {
        match self.visible(current)? {
            PlanState::Loaded(PlansSnapshot::Stages(list)) if !list.plans.is_empty() => {
                Some((self.ticket, self.selection))
            }
            _ => None,
        }
    }

    pub fn select(
        &mut self,
        current: Option<&PlansScope>,
        ticket: u64,
        from: usize,
        to: usize,
    ) -> bool {
        if self.selected(current) != Some((ticket, from)) {
            return false;
        }
        match self.visible(current) {
            Some(PlanState::Loaded(PlansSnapshot::Stages(list))) if to < list.plans.len() => {
                self.selection = to;
                self.comparison = None;
                true
            }
            _ => false,
        }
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
        let first = panel.start(Some(a.clone()), false).unwrap();
        assert!(!panel.finish(&first, Some(&b), None));
        assert!(panel.visible(Some(&b)).is_none());
        panel.close();
        let second = panel.start(Some(a.clone()), false).unwrap();
        let third = panel.start(Some(a.clone()), false).unwrap();
        assert!(!panel.finish(&first, Some(&a), None));
        assert!(!panel.finish(&second, Some(&a), None));
        assert!(panel.finish(
            &third,
            Some(&a),
            PlanCounts::parse(sample("one"), "one").map(PlansSnapshot::Legacy)
        ));
        assert!(matches!(
            panel.visible(Some(&a)),
            Some(PlanState::Loaded(_))
        ));
        let retry = panel.start(Some(a.clone()), false).unwrap();
        assert!(panel.finish(&retry, Some(&a), None));
        assert_eq!(panel.visible(Some(&a)), Some(&PlanState::Unavailable));
        assert!(panel.start(None, false).is_none());
        assert_eq!(panel.visible(None), Some(&PlanState::Unregistered));
    }

    #[test]
    fn exact_typed_stages_and_snapshot_local_selection() {
        let value = json!({"kind":"nativeExecutionPlansV2","workspace":"one","hasMore":false,
            "plans":[{"status":"draft","detail":{"stallPolicy":"ask","stages":[{"fallbackCount":2}]}},
                     {"status":"approved","detail":null}]});
        let parse = || PlanListing::parse(value.clone(), "one").map(PlansSnapshot::Stages);
        assert!(PlanListing::parse(value.clone(), "wrong").is_none());
        let mut raw = value.clone();
        raw["plans"][0]["detail"]["stages"][0]["command"] = json!("private");
        assert!(PlanListing::parse(raw, "one").is_none());
        let mut unknown = value.clone();
        unknown["plans"][0]["detail"]["stallPolicy"] = json!("unknown");
        assert!(PlanListing::parse(unknown, "one").is_none());
        let scope = PlansScope {
            generation: 1,
            workspace: "one".into(),
        };
        let mut panel = ExecutionPlansPanel::default();
        let request = panel.start(Some(scope.clone()), true).unwrap();
        assert!(panel.finish(&request, Some(&scope), parse()));
        let (ticket, from) = panel.selected(Some(&scope)).unwrap();
        assert!(!panel.select(None, ticket, from, 1));
        assert!(!panel.select(Some(&scope), ticket, from, 2));
        assert!(panel.select(Some(&scope), ticket, from, 1));
        assert!(!panel.select(Some(&scope), ticket, from, 0));
        let updated = panel.start(Some(scope.clone()), true).unwrap();
        assert!(!panel.finish(&request, Some(&scope), parse()));
        assert!(panel.finish(&updated, Some(&scope), parse()));
        assert!(!panel.select(Some(&scope), ticket, 0, 1));
        assert_eq!(panel.selected(Some(&scope)).unwrap().1, 0);
        panel.close();
        assert!(!panel.select(Some(&scope), ticket, 0, 1));
    }

    #[test]
    fn exact_draft_comparison_survives_reordering_and_fails_closed() {
        fn draft(reference: &str, version: &str) -> serde_json::Value {
            json!({"status":"draft","detail":{"stallPolicy":"ask","stages":[{"fallbackCount":0}]},
                "review":{"reference":reference.repeat(32),"contentVersion":version.repeat(32)}})
        }
        let listing = |plans| json!({"kind":"nativeExecutionPlansV3","workspace":"one","hasMore":false,"plans":plans});
        let parse = |value| PlanListing::parse(value, "one").map(PlansSnapshot::Stages);
        let scope = PlansScope { generation: 1, workspace: "one".into() };
        let mut panel = ExecutionPlansPanel::default();
        let first = panel.start(Some(scope.clone()), true).unwrap();
        let a = draft("a","1");
        let b = draft("b","2");
        assert!(parse(listing(vec![a.clone(), a.clone()])).is_none());
        assert!(parse(listing(vec![draft("G","2")])).is_none());
        let mut wrong_state = a.clone();
        wrong_state["status"] = json!("approved");
        assert!(parse(listing(vec![wrong_state])).is_none());
        let mut wrong_kind = listing(vec![a.clone()]);
        wrong_kind["kind"] = json!("nativeExecutionPlansV2");
        assert!(parse(wrong_kind).is_none());
        assert!(panel.finish(&first, Some(&scope), parse(listing(vec![a.clone(), b.clone()]))));
        let refresh = panel.start(Some(scope.clone()), true).unwrap();
        assert!(!panel.finish(&first, Some(&scope), parse(listing(vec![b.clone()]))));
        let wrong_generation = PlansScope { generation: 2, workspace: scope.workspace.clone() };
        assert!(!panel.finish(&refresh, Some(&wrong_generation), parse(listing(vec![a.clone()]))));
        assert!(panel.finish(&refresh, Some(&scope), parse(listing(vec![b.clone(), a.clone()]))));
        assert_eq!(panel.selected(Some(&scope)).unwrap().1, 1);
        assert_eq!(panel.comparison(Some(&scope)), Some(DraftComparison::Unchanged));
        assert_eq!(panel.comparison(Some(&wrong_generation)), None);
        let refresh = panel.start(Some(scope.clone()), true).unwrap();
        assert!(panel.finish(&refresh, Some(&scope), parse(listing(vec![draft("a","3"), b.clone()]))));
        assert_eq!(panel.selected(Some(&scope)).unwrap().1, 0);
        assert_eq!(panel.comparison(Some(&scope)), Some(DraftComparison::Changed));
        let refresh = panel.start(Some(scope.clone()), true).unwrap();
        assert!(panel.finish(&refresh, Some(&scope), parse(listing(vec![b]))));
        assert_eq!(panel.comparison(Some(&scope)), Some(DraftComparison::Unavailable));
        panel.close();
        assert_eq!(panel.comparison(Some(&scope)), None);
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
            "Draft",
            "Approved",
            "Rejected",
            "Previous plan",
            "Next plan",
            "Only the 24 most recent plans are shown.",
            "Stage details are unavailable for this plan.",
            "Stage details are unavailable from this Host.",
            "Ask when stalled",
            "Use fallback when stalled",
            "Wait when stalled",
            "Stage",
            "Fallback profiles",
            "Review stage details",
            "Back to plan counts",
            "Check draft for changes",
            "The selected draft matched the previous check.",
            "The selected draft changed since the previous check.",
            "The previous draft could not be verified.",
            "Local draft reference",
            "Plan names and profiles are hidden. This view cannot approve a draft.",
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
