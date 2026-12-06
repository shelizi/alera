//! Desktop quit policy: the Host remains authoritative for live work counts.
use crate::runtime_host_client::RuntimeHostRpcClient;
use serde_json::{json, Value};
use std::path::Path;

fn busy_counts(message: &str) -> Option<[u64; 4]> {
    let rest = message.strip_prefix("Runtime host has ")?;
    let (agents, rest) = rest.split_once(" active agent(s), ")?;
    let (sessions, rest) = rest.split_once(" active terminal session(s), ")?;
    let (jobs, rest) = rest.split_once(" active background job(s), and ")?;
    let push = rest.strip_suffix(" active push subscription(s). Retry with --force to stop it.")?;
    Some([agents.parse().ok()?, sessions.parse().ok()?, jobs.parse().ok()?, push.parse().ok()?])
}

pub(super) async fn prepare(runtime_dir: &Path, force_instance: Option<&str>) -> Value {
    let unknown = || json!({"status":"unknown"});
    let control_exists = runtime_dir.join("host.json").is_file() || runtime_dir.join("runtime-host.json").is_file();
    if !control_exists {
        return json!({"status":"notRunning"});
    }
    let Ok(Some(mut client)) = RuntimeHostRpcClient::connect(runtime_dir).await else { return unknown(); };
    let Ok(status) = client.request_value_with_deadline("status.get", &json!({}), 1200).await else { return unknown(); };
    if status["persistent"] == true {
        return json!({"status":"leftOpen"});
    }
    // Older Hosts cannot enforce an atomic non-persistent identity check.
    // In that case do not send a shutdown request at all.
    let Some(instance) = status["appQuitInstance"].as_str().filter(|id| uuid::Uuid::parse_str(id).is_ok()) else {
        return unknown();
    };
    if status["persistent"] != false || force_instance.is_some_and(|id| id != instance) {
        return unknown();
    }
    let force = force_instance.is_some();
    match client.request_value_with_deadline("host.shutdown", &json!({
        "force": force, "appQuitInstance": instance
    }), 2000).await {
        Ok(value) if value["stopped"] == true && value["forced"] == force => json!({"status":"stopped"}),
        Err(error) if !force => {
            match busy_counts(&error.to_string()) {
                Some([0, 0, 0, push]) if push > 0 => json!({"status":"leftOpen"}),
                Some([agents, sessions, jobs, push]) if agents > 0 || sessions > 0 || jobs > 0 => json!({
                    "status":"busy", "instance":instance, "agents":agents,
                    "sessions":sessions, "jobs":jobs, "push":push,
                }),
                _ => unknown(),
            }
        }
        _ => unknown(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_only_complete_host_busy_messages() {
        assert_eq!(busy_counts("Runtime host has 2 active agent(s), 3 active terminal session(s), 4 active background job(s), and 1 active push subscription(s). Retry with --force to stop it."), Some([2,3,4,1]));
        assert_eq!(busy_counts("Runtime host has 0 active agent(s), 0 active terminal session(s), 0 active background job(s), and 1 active push subscription(s). Retry with --force to stop it."), Some([0,0,0,1]));
        assert_eq!(busy_counts("App quit no longer owns this non-persistent runtime."), None);
    }
}
