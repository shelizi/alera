//! Shared, sanitized operator views. No arbitrary text from status files.
use super::super::diagnostics_overview::{backup_state, bytes, Observation};
use super::{alert_label, alert_state, integer, state, timestamp};
use crate::database::DatabaseDriver;
use serde_json::Value;
use std::fmt::Write;

fn event_label(value: &Value) -> &'static str {
    match value.as_str() {
        Some("activated") => "Activated",
        Some("cleared") => "Cleared",
        Some("interrupted") => "Monitoring interrupted",
        Some("configurationChanged") => "Configuration changed",
        _ => "Unknown event",
    }
}

fn resource_alert(value: &Value) -> &'static str {
    match value.as_str() {
        Some("active") => "Active",
        Some("pending") => "Qualifying samples",
        Some("normal") => "Normal",
        Some("disabled") => "Disabled",
        _ => "Unknown",
    }
}

fn scheduler_state(value: &Value) -> &'static str {
    match value.as_str() {
        Some("starting") => "Starting",
        Some("running") => "Checking",
        Some("waiting") => "Waiting",
        Some("retrying") => "Retrying after failure",
        _ => "Unknown / not configured",
    }
}

fn failure_alert(value: &Value) -> &'static str {
    match value.as_bool() {
        Some(true) => "Active",
        Some(false) => "No observed failure",
        None => "Unknown",
    }
}

fn percent(value: &Value) -> String {
    value
        .as_u64()
        .map(|value| format!("{value}%"))
        .unwrap_or_else(|| "Unknown".into())
}

fn resource_rows(live: &Value) -> Vec<(&'static str, String, String, &'static str)> {
    let resources = &live["serverResources"];
    [
        ("Process CPU (100% = one core)", "cpuPercent", true),
        ("Process resident memory", "residentBytes", false),
        ("Database volume free", "databaseFreeBytes", false),
        ("Backup volume free", "backupFreeBytes", false),
        ("Diagnostics volume free", "diagnosticsFreeBytes", false),
    ]
    .into_iter()
    .map(|(label, key, cpu)| {
        let metric = &resources[key];
        let format: fn(&Value) -> String = if cpu { percent } else { bytes };
        (
            label,
            format(&metric["value"]),
            format(&metric["threshold"]),
            resource_alert(&metric["alert"]),
        )
    })
    .collect()
}

pub(super) fn append_details(
    out: &mut String,
    resources: &Value,
    backups: &Value,
    history: &Value,
    live: &Value,
) {
    out.push_str("<div class=\"grid\"><section class=\"panel\"><h2>Scheduled backups</h2>");
    let _ = write!(out, "<p>{}</p><table><tbody><tr><td>Completed snapshots</td><td>{}</td></tr><tr><td>Retained data</td><td>{}</td></tr><tr><td>Latest completion</td><td>{}</td></tr><tr><td>Storage budget</td><td>{}</td></tr></tbody></table><p><small>Completion records only. Not a fresh integrity check or proof that scheduling is running.</small></p></section>", backup_state(&backups["state"]), integer(&backups["completedCount"]), bytes(&backups["completedBytes"]), timestamp(backups["latestCompletedAt"].as_i64()), bytes(&backups["maxBytes"]));
    out.push_str("<section class=\"panel\"><h2>SQLite storage</h2>");
    let _ = write!(out, "<p>{}</p><table><tbody><tr><td>Database</td><td>{}</td></tr><tr><td>WAL</td><td>{}</td></tr><tr><td>Shared memory file</td><td>{}</td></tr><tr><td>Observed file total</td><td>{}</td></tr></tbody></table><p><small>File lengths only; not disk allocation, free disk space or process memory.</small></p></section></div>",
        match resources["state"].as_str() { Some("observed")=>"Observed",Some("postgres")=>"Not applicable (PostgreSQL)",_=>"Unavailable"},
        bytes(&resources["databaseBytes"]),bytes(&resources["walBytes"]),bytes(&resources["shmBytes"]),bytes(&resources["sqliteFileBytes"]));
    out.push_str("<div class=\"grid\"><section class=\"panel\"><h2>Server resource observations</h2><table><thead><tr><th>Metric</th><th>Observed</th><th>Threshold</th><th>Alert</th></tr></thead><tbody>");
    for (label, value, threshold, alert) in resource_rows(live) {
        let class = if alert == "Active" { "active" } else { "" };
        let _ = write!(out,"<tr><td>{label}</td><td>{value}</td><td>{threshold}</td><td class=\"{class}\">{alert}</td></tr>");
    }
    out.push_str("</tbody></table><p><small>CPU is per logical core, not total host utilization. Disk free is caller-available space; memory is current process resident size. Alerts require three consecutive samples.</small></p></section>");
    let scheduler = &live["backupScheduler"];
    let _ = write!(out,"<section class=\"panel\"><h2>Backup scheduler health</h2><p>{}</p><table><tbody><tr><td>Failure alert</td><td>{}</td></tr><tr><td>Consecutive failures</td><td>{}</td></tr><tr><td>Last successful check</td><td>{}</td></tr><tr><td>Last failed check</td><td>{}</td></tr><tr><td>Next scheduled attempt</td><td>{}</td></tr></tbody></table><p><small>A successful check includes verification and retention; not necessarily a new backup. Counters are process-local.</small></p></section></div>",scheduler_state(&scheduler["state"]),failure_alert(&scheduler["failureAlert"]),integer(&scheduler["consecutiveFailures"]),timestamp(scheduler["lastSuccessAt"].as_i64()),timestamp(scheduler["lastFailureAt"].as_i64()),timestamp(scheduler["nextAttemptAt"].as_i64()));
    out.push_str("<section class=\"panel\"><h2>Recent alert events</h2><p>Newest first. Resource and backup transitions reflect minute observations; short-lived transitions may not be retained. Monitoring interruptions and policy changes are not recoveries. Showing up to 20 of the retained events.</p><div class=\"scroll\"><table><thead><tr><th>Observed at (UTC)</th><th>Rule</th><th>Threshold</th><th>Event</th></tr></thead><tbody>");
    if let Some(events) = history["alertEvents"]
        .as_array()
        .filter(|events| !events.is_empty())
    {
        for event in events.iter().take(20) {
            let _ = write!(
                out,
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                timestamp(event["observedAt"].as_i64()),
                alert_label(&event["rule"]),
                integer(&event["threshold"]),
                event_label(&event["kind"])
            );
        }
    } else {
        out.push_str("<tr><td colspan=\"4\">No recorded alert transitions.</td></tr>");
    }
    out.push_str("</tbody></table></div></section>");
}

pub(super) fn terminal_frame(driver: DatabaseDriver, report: &Observation) -> String {
    let mut out = String::with_capacity(2048);
    let live = &report.live;
    let history = &report.history;
    let backups = &report.backups;
    let _ = writeln!(
        out,
        "Alera private Relay / live operator view ({})",
        driver.as_str()
    );
    let _ = writeln!(
        out,
        "{} | refresh: 5s | Ctrl+C to exit\n",
        timestamp(Some(report.now))
    );
    let _ = writeln!(
        out,
        "Live: {} | History: {}",
        state(&live["state"]),
        state(&history["state"])
    );
    let _ = writeln!(
        out,
        "WebSockets: {} | Runtimes: {} | Ready mobiles: {}",
        integer(&live["liveWebSocketCount"]),
        integer(&live["registeredRuntimes"]),
        integer(&live["readyMobileConnections"])
    );
    let _ = writeln!(
        out,
        "Socket slots: {} / {} | Queue: {} / {}",
        integer(&live["occupiedSocketSlots"]),
        integer(&live["socketLimit"]),
        bytes(&live["chargedQueueBytes"]),
        bytes(&live["queueByteLimit"])
    );
    let rate = |key: &str| {
        live["transport"]["rate"][key]
            .as_u64()
            .map(|n| format!("{:.1} KiB/s", n as f64 / 1024.0))
            .unwrap_or_else(|| "Unknown".into())
    };
    let _ = writeln!(
        out,
        "Received: {} | Sent: {}",
        rate("receivedBytesPerSecond"),
        rate("sentBytesPerSecond")
    );
    let _ = writeln!(
        out,
        "SQLite files: {} (WAL {})",
        bytes(&report.resources["sqliteFileBytes"]),
        bytes(&report.resources["walBytes"])
    );
    let _ = writeln!(
        out,
        "Backups: {} | Completed: {} | Retained: {}",
        backup_state(&backups["state"]),
        integer(&backups["completedCount"]),
        bytes(&backups["completedBytes"])
    );
    let _ = writeln!(
        out,
        "Latest completion: {} (not freshly verified)\n",
        timestamp(backups["latestCompletedAt"].as_i64())
    );
    let scheduler = &live["backupScheduler"];
    let _ = writeln!(
        out,
        "Scheduler: {} | Failure alert: {} | Next: {}",
        scheduler_state(&scheduler["state"]),
        failure_alert(&scheduler["failureAlert"]),
        timestamp(scheduler["nextAttemptAt"].as_i64())
    );
    out.push_str("\nServer resources\n");
    for (label, value, threshold, alert) in resource_rows(live) {
        let _ = writeln!(out, "  {label}: {value} | {alert} (threshold {threshold})");
    }
    out.push_str("\nRelay alert rules\n");
    if let Some(alerts) = history["alerts"].as_array().filter(|a| !a.is_empty()) {
        for alert in alerts {
            let _ = writeln!(
                out,
                "  {}: {} (threshold {})",
                alert_label(&alert["rule"]),
                alert_state(&alert["state"]).0,
                integer(&alert["threshold"])
            );
        }
    } else {
        out.push_str("  No alert observations.\n");
    }
    out.push_str("\nRecent events (last five)\n");
    if let Some(events) = history["alertEvents"].as_array().filter(|a| !a.is_empty()) {
        for event in events.iter().take(5) {
            let _ = writeln!(
                out,
                "  {} | {} | {}",
                timestamp(event["observedAt"].as_i64()),
                alert_label(&event["rule"]),
                event_label(&event["kind"])
            );
        }
    } else {
        out.push_str("  No recorded transitions.\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn views_keep_unknown_distinct_and_never_interpolate_arbitrary_strings() {
        let report = Observation {
            now: 100,
            live: json!({"state":"stale","liveWebSocketCount":null}),
            history: json!({"state":"stale","alertEvents":[{"rule":"<script>bad</script>","kind":"<script>bad</script>","observedAt":99}]}),
            resources: json!({"state":"unavailable","sqliteFileBytes":null}),
            backups: json!({"state":"overdue","completedCount":2,"latestCompletedAt":1,"managedDirectory":"private/path"}),
        };
        let terminal = terminal_frame(DatabaseDriver::Sqlite, &report);
        assert!(terminal.contains("WebSockets: Unknown"));
        assert!(terminal.contains("Past configured interval"));
        assert!(terminal.contains("not freshly verified"));
        assert!(!terminal.contains("private/path"));
        assert!(!terminal.contains("<script>"));
        let mut html = String::new();
        append_details(
            &mut html,
            &report.resources,
            &report.backups,
            &report.history,
            &report.live,
        );
        assert!(html.contains("Recent alert events"));
        assert!(html.contains("Completion records only"));
        assert!(html.contains("Unknown event"));
        assert!(!html.contains("private/path"));
        assert!(!html.contains("<script>"));
        assert!(html.contains("Server resource observations"));
        assert!(html.contains("Backup scheduler health"));
    }

    #[test]
    fn views_render_resource_threshold_and_scheduler_failure() {
        let report = Observation {
            now: 100,
            live: json!({"state":"fresh","serverResources":{
                "cpuPercent":{"value":250,"threshold":200,"alert":"active"},
                "residentBytes":{"value":1048576,"threshold":536870912,"alert":"normal"}
            },"backupScheduler":{"state":"retrying","failureAlert":true,"consecutiveFailures":2,"nextAttemptAt":400}}),
            history: json!({}),
            resources: json!({}),
            backups: json!({}),
        };
        let terminal = terminal_frame(DatabaseDriver::Sqlite, &report);
        assert!(terminal.contains("250% | Active (threshold 200%)"));
        assert!(terminal.contains("Retrying after failure | Failure alert: Active"));
        assert!(terminal.contains("Database volume free: Unknown"));
        let mut html = String::new();
        append_details(
            &mut html,
            &report.resources,
            &report.backups,
            &report.history,
            &report.live,
        );
        assert!(html.contains("250%"));
        assert!(html.contains("Retrying after failure"));
    }
}
