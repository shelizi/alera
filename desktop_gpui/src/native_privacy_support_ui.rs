//! Portable-build policy is visible, not an ineffective cloud toggle.
use super::*;
use alera_gpui_desktop::configuration_review::{ConfigurationReviewRequest, LocalBackupComparison, LocalConfigurationReview, ReviewStatus};
use alera_gpui_desktop::github_star::{self,StarStatus};

#[derive(Default)]
pub(super) struct PrivacySupportUi{
    configuration_review: ConfigurationReviewRequest,
    configuration_backup: ConfigurationReviewRequest<LocalBackupComparison>,
    policy_busy:bool,
    policy:Option<(Option<bool>,Option<bool>)>,
    policy_failed:bool,
    star_busy:bool,
    star:Option<StarStatus>,
    star_confirm:bool,
    star_write_unknown:bool,
}

impl Workbench{
    pub(super) fn refresh_privacy_policy(&mut self,cx:&mut Context<Self>){
        if self.privacy_support_ui.policy_busy{return;}
        let state=&mut self.privacy_support_ui;
        state.policy=None;state.policy_failed=false;
        let Some(bridge)=self.runtime_bridge.clone().or_else(||RuntimeCliBridge::discover().ok())else{state.policy_failed=true;cx.notify();return;};
        state.policy_busy=true;cx.notify();
        cx.spawn(async move|owner,cx|{
            let result=cx.background_spawn(async move{bridge.privacy_policy_snapshot()}).await;
            let _=owner.update(cx,|view,cx|{
                let state=&mut view.privacy_support_ui;
                state.policy_busy=false;
                match result{Ok(value)=>state.policy=Some(value),Err(_)=>state.policy_failed=true}
                cx.notify();
            });
        }).detach();
    }

    pub(super) fn leave_configuration_review(&mut self) {
        self.privacy_support_ui.configuration_review.close();
        self.privacy_support_ui.configuration_backup.close();
    }

    fn compare_local_configuration_backup(&mut self, cx: &mut Context<Self>) {
        if self.settings_section.as_deref() != Some("configurationSync") {
            return;
        }
        let ticket = self.privacy_support_ui.configuration_backup.begin();
        let bridge = self.runtime_bridge.clone();
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let comparison = cx.background_spawn(async move {
                let bridge = bridge.or_else(|| RuntimeCliBridge::discover().ok())?;
                let counts = bridge.management_relay()
                    .request("localConfigurationBackup", serde_json::json!({})).ok()?;
                LocalBackupComparison::parse(&counts)
            }).await;
            let _ = owner.update(cx, |view, cx| {
                if view.settings_section.as_deref() == Some("configurationSync")
                    && view.privacy_support_ui.configuration_backup.finish(ticket, comparison)
                {
                    cx.notify();
                }
            });
        }).detach();
    }

    fn refresh_configuration_review(&mut self, cx: &mut Context<Self>) {
        if self.settings_section.as_deref() != Some("configurationSync") {
            return;
        }
        let ticket = self.privacy_support_ui.configuration_review.begin();
        let Some(bridge) = self.runtime_bridge.clone().or_else(|| RuntimeCliBridge::discover().ok()) else {
            self.privacy_support_ui.configuration_review.finish(ticket, None);
            cx.notify();
            return;
        };
        cx.notify();
        cx.spawn(async move |owner, cx| {
            let review = cx.background_spawn(async move {
                let snapshot = bridge.desktop_settings_snapshot().ok()?;
                // Both methods use the existing authenticated/no-start local
                // CLI; neither contacts or changes the configured Cloud.
                let configured = bridge.privacy_policy_snapshot().ok().and_then(|policy| policy.0);
                LocalConfigurationReview::from_presence(&snapshot, configured)
            }).await;
            let _ = owner.update(cx, |view, cx| {
                if view.settings_section.as_deref() == Some("configurationSync")
                    && view.privacy_support_ui.configuration_review.finish(ticket, review)
                {
                    cx.notify();
                }
            });
        }).detach();
    }

    pub(super) fn render_configuration_policy(&self, title: &str, cx: &mut Context<Self>) -> gpui::AnyElement {
        let locale = self.settings_menu_locale;
        let review = &self.privacy_support_ui.configuration_review.status;
        let mut panel = div().p_3().bg(rgb(PANEL)).flex().flex_col().gap_2()
            .child(div().text_sm().child(tr(locale, title)))
            .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale,
                "This review reads local preference counts only. GPUI does not upload, download, or apply Cloud configuration.")))
            .child(native_components::compact_action(
                "configuration-review-local",
                tr(locale, if matches!(review, ReviewStatus::Idle) { "Review local preferences" } else { "Refresh" }),
                !matches!(review, ReviewStatus::Loading),
            ).on_click(cx.listener(|view, _, _, cx| view.refresh_configuration_review(cx))));

        match review {
            ReviewStatus::Idle => {}
            ReviewStatus::Loading => {
                panel = panel.child(div().text_sm().child(tr(locale, "Reading local preferences…")));
            }
            ReviewStatus::Unavailable => {
                panel = panel.child(div().text_sm().child(tr(locale, "Local preference status is unavailable.")))
                    .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale,
                        "Update or start the local Runtime Host to review preferences.")));
            }
            ReviewStatus::Ready(review) => {
                let cloud = match review.cloud_configured {
                    Some(true) => "Private Cloud is configured on this Host.",
                    Some(false) => "Private Cloud is not configured on this Host.",
                    None => "Local Host did not report Private Cloud status.",
                };
                panel = panel.child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale, cloud)));
                for domain in review.domains {
                    let counts = format!("{}: {}  ·  {}: {}  ·  {}: {}",
                        tr(locale, "Saved locally"), domain.saved,
                        tr(locale, "Using defaults"), domain.reported - domain.saved,
                        tr(locale, "Not reported"), domain.supported - domain.reported);
                    panel = panel.child(div().flex().flex_col()
                        .child(div().text_sm().child(tr(locale, domain.label)))
                        .child(div().text_xs().text_color(rgb(MUTED)).child(counts)));
                }
            }
        }
        let backup = &self.privacy_support_ui.configuration_backup.status;
        panel = panel
            .child(div().text_xs().text_color(rgb(MUTED)).child(tr(locale,
                "The local backup is from before the last configuration apply on this device, not Cloud history.")))
            .child(native_components::compact_action(
                "configuration-compare-local-backup",
                tr(locale, "Compare with local backup"),
                !matches!(backup, ReviewStatus::Loading),
            ).on_click(cx.listener(|view, _, _, cx| view.compare_local_configuration_backup(cx))));
        let summary = match backup {
            ReviewStatus::Idle => None,
            ReviewStatus::Loading => Some(tr(locale, "Comparing saved preferences…").to_string()),
            ReviewStatus::Unavailable => Some(tr(locale, "Local backup comparison is unavailable.").to_string()),
            ReviewStatus::Ready(LocalBackupComparison { changed: None }) => {
                Some(tr(locale, "No local backup for the current account.").to_string())
            }
            ReviewStatus::Ready(LocalBackupComparison { changed: Some(counts) }) => {
                let labels = ["General preferences", "Terminal display preferences", "Editor preferences"];
                Some(format!("{}: {}", tr(locale, "Saved preferences that differ"),
                    labels.iter().zip(counts).map(|(label, n)| format!("{}: {n}", tr(locale, label)))
                        .collect::<Vec<_>>().join("  · ")))
            }
        };
        if let Some(summary) = summary {
            panel = panel.child(div().text_xs().text_color(rgb(MUTED)).child(summary));
        }
        panel.into_any_element()
    }

    pub(super) fn render_crash_report_policy(&self,cx:&mut Context<Self>)->gpui::AnyElement{
        let state=&self.privacy_support_ui;
        let preference=match state.policy.as_ref().and_then(|p|p.1){
            Some(true)=>"Warning: an older Host reports crash reporting on. Update the Host to enforce local-only diagnostics.",
            Some(false)=>"Host crash-report preference: off.",
            None=>"Host crash-report preference unavailable.",
        };
        div().p_3().bg(rgb(PANEL)).flex().flex_col().gap_2()
            .child(div().text_sm().child(tr(self.settings_menu_locale,"Send Crash Reports")))
            .child(div().text_sm().child("Disabled by local-only privacy policy"))
            .child(div().text_xs().text_color(rgb(MUTED)).child(preference))
            .child(div().text_xs().text_color(rgb(MUTED)).child("GPUI does not initialize a crash-reporting SDK. Local logs and manual Export Diagnostics remain available."))
            .child(native_components::compact_action("refresh-crash-policy","Refresh Host Status",!state.policy_busy)
                .on_click(cx.listener(|view,_,_,cx|view.refresh_privacy_policy(cx))))
            .into_any_element()
    }

    fn run_github_star(&mut self,write:bool,cx:&mut Context<Self>){
        let state=&mut self.privacy_support_ui;
        if self.settings_section.as_deref()!=Some("application")||state.star_busy{return;}
        if write {
            if state.star!=Some(StarStatus::NotStarred)||state.star_write_unknown{return;}
            if !state.star_confirm{state.star_confirm=true;cx.notify();return;}
        }
        state.star_confirm=false;state.star_busy=true;cx.notify();
        cx.spawn(async move|owner,cx|{
            let result=cx.background_spawn(async move{if write{github_star::star()}else{github_star::check()}}).await;
            let _=owner.update(cx,|view,cx|{
                let state=&mut view.privacy_support_ui;
                state.star_busy=false;state.star=Some(result);
                if write{state.star_write_unknown=result!=StarStatus::Starred;}
                else if result!=StarStatus::Unavailable{state.star_write_unknown=false;}
                cx.notify();
            });
        }).detach();
    }

    pub(super) fn render_github_star(&self,cx:&mut Context<Self>)->gpui::AnyElement{
        let state=&self.privacy_support_ui;
        let status=if state.star_busy{"Contacting GitHub…"}else if state.star_write_unknown{"Star result unconfirmed. Check status before retrying."}else{
            match state.star{Some(StarStatus::Starred)=>"Starred",Some(StarStatus::NotStarred)=>"Not starred",
                Some(StarStatus::Unavailable)=>"GitHub CLI not installed, not authenticated, or unavailable.",None=>"Check the authenticated GitHub account's star status."}
        };
        let mut panel=div().p_3().bg(rgb(PANEL)).flex().flex_col().gap_2()
            .child(div().text_sm().child(tr(self.settings_menu_locale,"Star Alera on GitHub")))
            .child(div().text_xs().text_color(rgb(MUTED)).child(status))
            .child(div().flex().flex_wrap().gap_2()
                .child(native_components::compact_action("check-github-star","Check Status",!state.star_busy)
                    .on_click(cx.listener(|view,_,_,cx|view.run_github_star(false,cx))))
                .child(native_components::compact_action("star-alera",if state.star_confirm{"Confirm Star"}else{"Star"},!state.star_busy&&!state.star_write_unknown&&state.star==Some(StarStatus::NotStarred))
                    .on_click(cx.listener(|view,_,_,cx|view.run_github_star(true,cx))))
                .child(native_components::compact_action("open-alera-repository","Open GitHub",true)
                    .on_click(cx.listener(|_,_,_,cx|cx.open_url(github_star::REPOSITORY_URL)))));
        if state.star_confirm{
            panel=panel.child(div().text_xs().text_color(rgb(MUTED)).child("Confirm starring leynier/alera using your authenticated gh account."))
                .child(native_components::compact_action("cancel-alera-star","Cancel",true)
                    .on_click(cx.listener(|view,_,_,cx|{view.privacy_support_ui.star_confirm=false;cx.notify();})));
        }
        panel.into_any_element()
    }
}
