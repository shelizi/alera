//! Local Configuration Sync status. Only finite domain counts leave this projection.
use serde_json::Value;

const GENERAL: &[&str] = &[
    "general.confirmProjectRemoval",
    "general.confirmWorkspaceRemoval",
    "general.showTrayIcon",
    "general.showDockBadge",
    "general.showTrayBadge",
    "general.autoArchiveWorkspacesAfterDays",
];
const TERMINAL: &[&str] = &[
    "terminal.fontSize",
    "terminal.lineHeight",
    "terminal.paddingX",
    "terminal.paddingY",
    "terminal.cursorOpacity",
    "terminal.backgroundOpacity",
    "terminal.fontWeight",
    "terminal.tuiScrollSensitivity",
    "terminal.cursorBlink",
    "terminal.showComposerByDefault",
    "terminal.cursorShape",
    "terminal.toolbarCorner",
];
const EDITOR: &[&str] = &[
    "editor.tabSize",
    "editor.autosaveEnabled",
    "editor.autosaveDelaySeconds",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DomainStatus {
    pub label: &'static str,
    pub saved: usize,
    pub reported: usize,
    pub supported: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalConfigurationReview {
    pub cloud_configured: Option<bool>,
    pub domains: [DomainStatus; 3],
}

impl LocalConfigurationReview {
    /// The existing Host settings contract reports presence separately from
    /// effective values. Never retain or display those values in this surface.
    /// These three desktop domains are an explicit subset of the Classic
    /// private-preference allowlist, not a count of everything in its document.
    pub fn from_presence(snapshot: &Value, cloud_configured: Option<bool>) -> Option<Self> {
        let presence = snapshot.get("present")?.as_object()?;
        let domains = [
            ("General preferences", GENERAL),
            ("Terminal display preferences", TERMINAL),
            ("Editor preferences", EDITOR),
        ]
        .map(|(label, keys)| {
            let flags = keys.iter().filter_map(|key| presence.get(*key)?.as_bool());
            DomainStatus {
                label,
                saved: flags.clone().filter(|saved| *saved).count(),
                reported: flags.count(),
                supported: keys.len(),
            }
        });
        domains
            .iter()
            .any(|status| status.reported != 0)
            .then_some(Self {
                cloud_configured,
                domains,
            })
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub enum ReviewStatus {
    #[default]
    Idle,
    Loading,
    Unavailable,
    Ready(LocalConfigurationReview),
}

#[derive(Default)]
pub struct ConfigurationReviewRequest {
    generation: u64,
    pub status: ReviewStatus,
}
impl ConfigurationReviewRequest {
    pub fn begin(&mut self) -> u64 {
        self.close();
        self.status = ReviewStatus::Loading;
        self.generation
    }

    pub fn close(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.status = ReviewStatus::Idle;
    }

    pub fn finish(&mut self, generation: u64, result: Option<LocalConfigurationReview>) -> bool {
        if generation != self.generation || self.status != ReviewStatus::Loading {
            return false;
        }
        self.status = result.map_or(ReviewStatus::Unavailable, ReviewStatus::Ready);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn counts_only_explicit_boolean_presence_and_ignores_private_values() {
        let snapshot = json!({
            "values": {"editor.tabSize": 4, "terminal.fontSize": 13,
                "agents.defaultAgentProfileId": "private-profile", "token": "secret"},
            "present": {"editor.tabSize": true, "editor.autosaveEnabled": false,
                "general.language": true, "terminal.fontSize": "true",
                "agents.defaultAgentProfileId": true}
        });
        let result = LocalConfigurationReview::from_presence(&snapshot, Some(false)).unwrap();
        assert_eq!(result.cloud_configured, Some(false));
        assert_eq!(result.domains[0].reported, 0);
        assert_eq!(result.domains[1].reported, 0);
        assert_eq!(
            (result.domains[2].saved, result.domains[2].reported),
            (1, 2)
        );
        assert!(!format!("{result:?}").contains("private-profile"));
        assert!(!format!("{result:?}").contains("secret"));
        assert!(LocalConfigurationReview::from_presence(&json!({"values": {}}), None).is_none());
        assert!(LocalConfigurationReview::from_presence(
            &json!({"present": {"agents.defaultAgentProfileId": true}}),
            None
        )
        .is_none());
        let default_only = LocalConfigurationReview::from_presence(
            &json!({"present": {"editor.tabSize": false}}),
            None,
        )
        .unwrap();
        assert_eq!(
            (
                default_only.domains[2].saved,
                default_only.domains[2].reported
            ),
            (0, 1)
        );
    }

    #[test]
    fn refresh_close_and_reopen_reject_obsolete_replies() {
        let mut review = ConfigurationReviewRequest::default();
        let initial = review.begin();
        let refresh = review.begin();
        assert!(!review.finish(initial, None));
        review.close();
        assert!(!review.finish(refresh, None));
        let reopened = review.begin();
        assert!(!review.finish(refresh, None));
        assert!(review.finish(reopened, None));
        assert_eq!(review.status, ReviewStatus::Unavailable);
        assert!(!review.finish(reopened, None));
    }

    #[test]
    fn non_english_review_labels_exist() {
        use crate::native_i18n::{tr, UiLocale};
        for text in [
            "Review supported local preferences without syncing.",
            "Review local preferences",
            "General preferences",
            "Terminal display preferences",
            "Editor preferences",
            "Saved locally",
            "Using defaults",
            "Not reported",
            "Reading local preferences…",
            "Local preference status is unavailable.",
            "Update or start the local Runtime Host to review preferences.",
            "Private Cloud is configured on this Host.",
            "Private Cloud is not configured on this Host.",
            "Local Host did not report Private Cloud status.",
            "This review reads local preference counts only. GPUI does not upload, download, or apply Cloud configuration.",
        ] {
            for locale in [UiLocale::TraditionalChinese, UiLocale::SimplifiedChinese, UiLocale::Japanese] {
                assert_ne!(tr(locale, text), text, "{locale:?}: {text}");
            }
        }
    }
}
