//! The review of the lead settings as it is painted, with real clicks and a
//! synthetic answer of the Host. Nothing is sent.
use super::*;
use crate::native_semantic_navigation_ui::smoke::click_settings_action;

pub(crate) const STEPS: usize = 7;
const TEXT: &str = "Answer in one sentence.\ntoken=abcd1234efgh";

fn answer() -> Value {
    json!({"reply":{"supported":true,"reviewStamp":"stamp","headRevision":3,"revision":3,
        "deviceName":"Laptop","pending":false,"hasLead":true,"items":[
            {"id":"purpose","local":TEXT,"shared":"Answer in two sentences.",
                "change":"both","suggested":null,"confirm":true},
            {"id":"agent","local":null,"shared":null,"change":"elsewhere","suggested":"shared","confirm":false,
                "localAgent":{"provider":"claude","model":"Opus","effort":"high","readiness":"ready"},
                "sharedAgent":{"provider":"codex","model":null,"effort":null,"readiness":"agentMissing"}},
            {"id":"asksFirst","local":true,"shared":false,"change":"elsewhere","suggested":"shared","confirm":true},
            {"id":"wakesADay","local":200,"shared":50,"change":"elsewhere","suggested":"shared","confirm":false}],
        "purpose":{"text":TEXT,"shared":true,"share":false,
            "findings":[{"kind":"secret","line":2,"start":24,"length":18,"excerpt":"token=abcd…"}]},
        "agent":{"wanted":null,"inUse":{"provider":"claude","model":"Opus","effort":"high","readiness":"ready"}}}})
}

fn painted_ready(id: &str) -> Option<bool> {
    native_components::review_action(id).map(|(_, enabled)| enabled)
}

pub(crate) fn advance(
    step: usize,
    waited: usize,
    entity: &Entity<Workbench>,
    window: &mut Window,
    cx: &mut App,
) -> Result<bool, String> {
    // Time to look at the window from outside.
    let hold = std::env::var("ALERA_GPUI_LEAD_SETTINGS_HOLD");
    let hold = hold.ok().and_then(|ticks| ticks.parse().ok()).unwrap_or(0);
    match step {
        0 => entity.update(cx, |view, cx| {
            if view.runtime_bridge.is_some() {
                return Err("the smoke is not isolated".to_owned());
            }
            if std::env::var("ALERA_GPUI_LEAD_SETTINGS_LOCALE").as_deref() == Ok("zh-TW") {
                view.settings_menu_locale = UiLocale::TraditionalChinese;
            }
            // Nothing asks the Host of the user while this is set.
            view.private_cloud_busy = true;
            view.show_native_settings_section("configurationSync", cx)?;
            view.private_cloud_busy = false;
            view.private_cloud_snapshot = Some(json!({"cloudEnabled":true,"canEnable":true,
                "accountOperationPending":false,"activeOrigin":"https://alera.example.com",
                "account":{"accountId":"fixture"}}));
            view.lead_settings.state.take("bots-review", &answer());
            view.show_lead_text(cx);
            cx.notify();
            Ok(true)
        }),
        1 => {
            if painted_ready("lead-settings-publish") == Some(true) {
                return Err("an undecided review can be uploaded".into());
            }
            Ok(waited >= hold
                && click_settings_action("lead-settings-purpose-shared", entity, window, cx))
        }
        2 => Ok(click_settings_action("lead-settings-confirm-purpose", entity, window, cx)),
        3 => {
            if painted_ready("lead-settings-publish") != Some(false) {
                return Err("the other confirmation is not needed".into());
            }
            Ok(waited >= hold
                && click_settings_action("lead-settings-confirm-asksFirst", entity, window, cx))
        }
        4 => {
            if painted_ready("lead-settings-publish") != Some(true) {
                return Ok(false);
            }
            Ok(click_settings_action("lead-settings-purpose-local", entity, window, cx))
        }
        // The text of this computer is shown whole and can be uploaded.
        5 => {
            let shown = entity.read(cx).lead_text(cx);
            if shown.as_deref() != Some(TEXT) {
                return Err(format!("the text is not shown: {shown:?}"));
            }
            entity.read(cx).settings_catalog_scroll.scroll_to_bottom();
            Ok(waited >= hold && painted_ready("lead-settings-publish") == Some(true))
        }
        // An edited one has to be checked again.
        _ => {
            entity.update(cx, |view, cx| {
                if let Some(input) = &view.lead_settings.text {
                    input.update(cx, |input, cx| input.set_query("Something else", cx));
                }
            });
            Ok(waited >= hold
                && waited > 2
                && painted_ready("lead-settings-publish") == Some(false)
                && painted_ready("lead-settings-check") == Some(true))
        }
    }
}
