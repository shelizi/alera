//! Classic's "Use Reset" for Codex rate-limit reset credits. It spends a real
//! credit, so it always asks first and Enter never answers.
use super::*;
use crate::native_status_bar::StatusBar;
use alera_gpui_desktop::agent_quota::{
    merge_quota_snapshots, parse_quota_snapshots, QuotaSnapshot,
};
use alera_gpui_desktop::agent_quota_codex_reset::{expiry_text, outcome_message};
use alera_gpui_desktop::workbench_toast::ToastTone;
use std::rc::Rc;

impl StatusBar {
    pub(super) fn codex_reset_panel(
        &self,
        index: usize,
        snapshot: &QuotaSnapshot,
        owner: gpui::WeakEntity<Self>,
    ) -> Option<gpui::Div> {
        let credits = snapshot.rate_limit_reset_credits.as_ref()?;
        if snapshot.provider != "codex" {
            return None;
        }
        let locale = self.inputs.locale;
        let count = credits.available_count.max(0);
        let available = if count == 1 {
            format!("{count} Rate-Limit Reset Available")
        } else {
            format!("{count} Rate-Limit Resets Available")
        };
        let expiry = expiry_text(
            credits.next_expires_at,
            chrono::Utc::now().timestamp_millis(),
        );
        let busy = self.codex_reset.busy();
        let enabled = credits.can_consume && !busy;
        let revision = credits.offer_revision.clone();
        Some(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .text_size(px(11.0))
                        .text_color(rgb(MUTED))
                        .child(tr_message(locale, &available))
                        .children(expiry.map(|text| div().child(tr_message(locale, &text)))),
                )
                .when(count > 0, |row| {
                    let label = if busy { "Applying..." } else { "Use Reset" };
                    row.child(
                        Button::new(("native-codex-reset", index))
                            .small()
                            .ghost()
                            .label(tr(locale, label))
                            .disabled(!enabled)
                            .on_click(move |_, window, cx| {
                                ask_codex_reset(
                                    owner.clone(),
                                    revision.clone(),
                                    locale,
                                    window,
                                    cx,
                                );
                            }),
                    )
                }),
        )
    }

    fn use_codex_reset(&mut self, revision: String, cx: &mut Context<Self>) {
        let Some(mutation) = self
            .codex_reset
            .begin(&revision, || uuid::Uuid::new_v4().to_string())
        else {
            return;
        };
        let bridge = self.runtime_bridge(cx);
        cx.notify();
        cx.spawn(async move |view, cx| {
            let sent = revision.clone();
            let result = cx
                .background_spawn(async move {
                    bridge
                        .ok_or_else(|| "Alera CLI is unavailable".to_owned())?
                        .consume_codex_reset_credit(&sent, &mutation)
                        .map_err(|error| error.to_string())
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.codex_reset_answered(&revision, result, cx)
            });
        })
        .detach();
    }

    fn codex_reset_answered(
        &mut self,
        revision: &str,
        result: Result<serde_json::Value, String>,
        cx: &mut Context<Self>,
    ) {
        self.codex_reset.finish(revision, result.is_ok());
        let locale = self.inputs.locale;
        let (tone, message) = match result {
            Ok(answer) => {
                let snapshots = serde_json::json!({"snapshots": [answer["snapshot"]]});
                if let Ok(fresh) = parse_quota_snapshots(&snapshots) {
                    // A refresh that started earlier would bring the old count back.
                    self.quota_request = self.quota_request.wrapping_add(1);
                    self.quota_loading = false;
                    self.quota_snapshots =
                        merge_quota_snapshots(&self.quota_snapshots, fresh, true);
                }
                let (message, applied) = outcome_message(&answer);
                let tone = if applied {
                    ToastTone::Success
                } else {
                    ToastTone::Info
                };
                (tone, tr(locale, message).to_string())
            }
            Err(error) => (
                ToastTone::Error,
                tr_message(locale, &format!("Codex reset failed: {error}")).to_string(),
            ),
        };
        let _ = self
            .workbench
            .update(cx, |view, cx| view.show_toast(tone, message, cx));
        cx.notify();
    }
}

fn ask_codex_reset(
    owner: gpui::WeakEntity<StatusBar>,
    revision: String,
    locale: UiLocale,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    // The popover would stay above the question.
    let _ = owner.update(cx, |view, cx| {
        view.quota_popover_open = false;
        view.quota_popover_account = None;
        view.quota_hover_target = None;
        cx.notify();
    });
    window.open_alert_dialog(cx, move |dialog, _, _| {
        let (owner, revision) = (owner.clone(), revision.clone());
        let on_confirm: Rc<dyn Fn(&mut Window, &mut gpui::App)> =
            Rc::new(move |_: &mut Window, cx: &mut gpui::App| {
                let _ = owner.update(cx, |view, cx| view.use_codex_reset(revision.clone(), cx));
            });
        dialog
            .title(tr(locale, "Use Codex Reset"))
            .width(px(420.))
            .description(div().text_sm().child(tr(
                locale,
                "Use one Codex rate-limit reset credit? Alera will re-check the active account and offer before applying it.",
            )))
            .footer(native_delete_question::question_footer(
                locale,
                tr(locale, "Use Reset"),
                false,
                on_confirm,
            ))
            .on_ok(|_, _, _| false)
    });
}
