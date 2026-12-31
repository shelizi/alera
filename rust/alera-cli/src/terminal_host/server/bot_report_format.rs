//! Host RPC handler and language resolution for the Agent report format
//! setting (`outline` default vs `full` legacy behavior).
use super::room_requests::parse;
use super::ServerActor;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::runtime::BotReportFormat;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReportFormatRequest {
    format: BotReportFormat,
}

impl ServerActor {
    pub(super) async fn set_bot_report_format(&self, payload: &Value) -> HostResult<Value> {
        let request: ReportFormatRequest = parse(payload)?;
        self.runtime_store
            .set_bot_report_format(request.format)
            .await
            .map_err(|error| HostError::state(error.to_string()))?;
        self.notice_room(None);
        Ok(json!({"saved": true}))
    }

    pub(super) async fn current_report_language(&self) -> String {
        if let Ok(value) = self
            .runtime_store
            .desktop_shared_setting("general.language")
            .await
        {
            if let Some(lang) = value.as_str() {
                if matches!(
                    lang,
                    "english" | "traditionalChinese" | "simplifiedChinese" | "japanese"
                ) {
                    return lang.to_owned();
                }
            }
        }
        system_language_hint()
    }
}

fn system_language_hint() -> String {
    #[cfg(windows)]
    {
        extern "system" {
            fn GetUserDefaultLocaleName(name: *mut u16, count: i32) -> i32;
        }
        let mut buffer = [0u16; 85];
        let count = unsafe { GetUserDefaultLocaleName(buffer.as_mut_ptr(), buffer.len() as i32) };
        if count > 1 {
            let tag = String::from_utf16_lossy(&buffer[..(count as usize - 1)]);
            if let Some(lang) = parse_locale_tag(&tag) {
                return lang.to_owned();
            }
        }
    }
    for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(raw) = std::env::var(key) {
            if let Some(lang) = parse_locale_tag(&raw) {
                return lang.to_owned();
            }
        }
    }
    "english".to_owned()
}

fn parse_locale_tag(raw: &str) -> Option<&'static str> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.starts_with("ja") {
        return Some("japanese");
    }
    if lower.starts_with("zh") {
        if lower.contains("hans")
            || lower.contains("_cn")
            || lower.contains("-cn")
            || lower.contains("_sg")
            || lower.contains("-sg")
        {
            return Some("simplifiedChinese");
        }
        return Some("traditionalChinese");
    }
    if lower.starts_with("en") {
        return Some("english");
    }
    None
}

#[cfg(test)]
#[path = "bot_report_format_tests.rs"]
mod bot_report_format_tests;
