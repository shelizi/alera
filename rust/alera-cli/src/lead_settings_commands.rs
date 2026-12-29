//! The lead settings of the account for the native desktop app.
use crate::runtime_host_client::RuntimeHostRpcClient;
use crate::terminal_host::protocol::RUNTIME_HOST_LEAD_SETTINGS_SYNC_CAPABILITY;
use anyhow::Result;
use serde_json::{json, Value};

fn route(action: &str) -> Option<&'static str> {
    Some(match action {
        "review" => "configuration.cloud.botsReview",
        "history" => "configuration.cloud.botsHistory",
        "apply" => "configuration.cloud.botsApply",
        "retry" => "configuration.cloud.botsRetry",
        _ => return None,
    })
}

fn knows_lead_settings(status: &Value) -> bool {
    let known = status["runtimeCapabilities"].as_array();
    known.is_some_and(|known| {
        known
            .iter()
            .any(|name| name == RUNTIME_HOST_LEAD_SETTINGS_SYNC_CAPABILITY)
    })
}

/// Unlike the other preferences, the app has to say what went wrong: a server
/// or a Host that is too old, a missing Agent or a review that is outdated.
/// The messages of the Host for these requests hold no setting.
fn answer(reply: Result<Value>) -> Value {
    match reply {
        Ok(reply) => json!({"reply":reply}),
        Err(error) => json!({"error":error.to_string()}),
    }
}

pub(crate) async fn run(client: &mut RuntimeHostRpcClient, action: &str, payload: &Value) -> i32 {
    let Some(route) = route(action) else {
        return 1;
    };
    let shown = match client.request_value("status.get", &json!({})).await {
        Ok(status) if !knows_lead_settings(&status) => json!({"hostTooOld":true}),
        Ok(_) => answer(client.request_value(route, payload).await),
        Err(error) => answer(Err(error)),
    };
    println!("{shown}");
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_host_is_named_and_errors_stay_readable() {
        assert!(!knows_lead_settings(
            &json!({"runtimeCapabilities":["configurationSyncV1"]})
        ));
        assert!(knows_lead_settings(
            &json!({"runtimeCapabilities":["leadSettingsSyncV1"]})
        ));
        assert_eq!(answer(Ok(json!({"a":1}))), json!({"reply":{"a":1}}));
        let failed = answer(Err(anyhow::anyhow!("Review them again.")));
        assert_eq!(failed, json!({"error":"Review them again."}));
    }
}
