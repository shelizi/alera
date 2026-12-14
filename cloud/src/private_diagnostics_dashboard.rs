//! Offline, read-only HTML report. Never starts an HTTP server or loads scripts.
use super::{diagnostics_overview::Observation, live_diagnostics};
use crate::database::DatabaseDriver;
use anyhow::{ensure, Context};
use serde_json::Value;
use std::{
    fmt::Write as _,
    fs,
    io::{ErrorKind, Write as _},
    path::Path,
};

#[path = "private_diagnostics_views.rs"]
mod views;

const STYLE: &str = r#"
:root{color-scheme:light dark;font:15px system-ui,sans-serif;--paper:#f5f7fb;--panel:#fff;--ink:#172133;--muted:#52647a;--line:#dbe2eb;--a:#1769c2;--b:#087f77;--c:#b66a11}
@media(prefers-color-scheme:dark){:root{--paper:#101722;--panel:#192433;--ink:#e9eff7;--muted:#abbad0;--line:#344256;--a:#72b7ff;--b:#5ed8c1;--c:#ffc075}}
*{box-sizing:border-box}body{margin:0;background:var(--paper);color:var(--ink)}main{max-width:1160px;margin:auto;padding:24px}
h1{font-size:1.8rem;margin:.3rem 0}h2{font-size:1.15rem;margin:0 0 12px}p{color:var(--muted);line-height:1.55}
.eyebrow{font-size:.8rem;text-transform:uppercase;letter-spacing:.12em;color:var(--muted)}
.grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,240px),1fr));gap:12px;margin:18px 0}
.charts{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,460px),1fr));gap:12px;margin:18px 0}
.panel{padding:18px;background:var(--panel);border:1px solid var(--line);border-radius:12px;min-width:0}
.metric{font-size:1.7rem;font-weight:650;font-variant-numeric:tabular-nums;margin:8px 0}
.muted,small{color:var(--muted)}svg{display:block;width:100%;height:auto;overflow:visible}svg text{font:12px system-ui,sans-serif;fill:var(--muted)}
.gridline{stroke:var(--line);stroke-width:1}.series{fill:none;stroke-width:2;stroke-linecap:round;stroke-linejoin:round}
.a{color:var(--a);stroke:var(--a)}.b{color:var(--b);stroke:var(--b)}.c{color:var(--c);stroke:var(--c)}
.dot{fill:currentColor;stroke:none}.legend{display:flex;gap:14px;flex-wrap:wrap;font-size:.8rem;margin:4px 0 0}
.swatch{display:inline-block;width:12px;height:3px;background:currentColor;vertical-align:middle;margin-right:5px}
table{border-collapse:collapse;width:100%;font-size:.9rem}th,td{text-align:left;padding:10px 6px;border-bottom:1px solid var(--line)}
th{font-size:.8rem;color:var(--muted)}.active{font-weight:700;color:var(--c)}.scroll{overflow-x:auto}footer{margin-top:24px;color:var(--muted);font-size:.82rem}
"#;

fn state(value: &Value) -> &'static str {
    match value.as_str() {
        Some("fresh") => "Fresh at export",
        Some("stale") => "Stale / historical only",
        Some("stopped") => "Stopped",
        Some("disabled") => "Disabled",
        Some("scopeMismatch") => "Configuration mismatch",
        _ => "Unavailable",
    }
}

fn number(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .filter(|value| value.is_finite() && *value >= 0.0)
}

fn integer(value: &Value) -> String {
    value
        .as_u64()
        .map(|n| n.to_string())
        .unwrap_or_else(|| "Unknown".into())
}

fn timestamp(value: Option<i64>) -> String {
    value
        .and_then(|value| chrono::DateTime::from_timestamp(value, 0))
        .map(|time| time.format("%Y-%m-%d %H:%M:%S UTC").to_string())
        .unwrap_or_else(|| "Unknown".into())
}

fn metric(out: &mut String, label: &str, value: &str, detail: &str) {
    let _ = write!(out, "<section class=\"panel\"><small>{label}</small><div class=\"metric\">{value}</div><small>{detail}</small></section>");
}

struct Series {
    label: &'static str,
    class: &'static str,
    key: &'static str,
    interval: bool,
    divisor: f64,
}

impl Series {
    fn value(&self, point: &Value) -> Option<f64> {
        let source = if self.interval {
            &point["interval"]
        } else {
            point
        };
        let value = self.key.split('.').fold(source, |value, key| &value[key]);
        number(value).map(|n| n / self.divisor)
    }
}

fn chart(
    out: &mut String,
    title: &str,
    unit: &str,
    samples: &[Value],
    series: &[Series],
    fixed_max: Option<f64>,
) {
    let _ = write!(out, "<section class=\"panel\"><h2>{title}</h2>");
    let maximum = fixed_max.unwrap_or_else(|| {
        series
            .iter()
            .flat_map(|line| samples.iter().filter_map(|point| line.value(point)))
            .fold(1.0_f64, f64::max)
    });
    let first = samples.first().and_then(|p| p["observedAt"].as_i64());
    let last = samples.last().and_then(|p| p["observedAt"].as_i64());
    let Some((first, last)) = first.zip(last) else {
        out.push_str("<p>No historical samples.</p></section>");
        return;
    };
    if !series
        .iter()
        .any(|line| samples.iter().any(|point| line.value(point).is_some()))
    {
        out.push_str("<p>No observations for this metric.</p></section>");
        return;
    }
    let span = last.saturating_sub(first).max(1) as f64;
    let _ = write!(out, "<svg viewBox=\"0 0 700 182\" role=\"img\" aria-label=\"{title}\"><line class=\"gridline\" x1=\"72\" y1=\"20\" x2=\"682\" y2=\"20\"/><line class=\"gridline\" x1=\"72\" y1=\"85\" x2=\"682\" y2=\"85\"/><line class=\"gridline\" x1=\"72\" y1=\"150\" x2=\"682\" y2=\"150\"/><text x=\"66\" y=\"24\" text-anchor=\"end\">{maximum:.1}</text><text x=\"66\" y=\"154\" text-anchor=\"end\">0</text><text x=\"72\" y=\"175\">{unit}</text></svg>");
    // Insert paths before the closing SVG tag. A discontinuity or unavailable
    // interval starts a new segment; it never draws a line across a gap.
    out.truncate(out.len() - "</svg>".len());
    for line in series {
        let mut path = String::new();
        let mut dots = String::new();
        let mut connected = false;
        for point in samples {
            if point["continuous"] != true {
                connected = false;
            }
            let Some((at, value)) = point["observedAt"].as_i64().zip(line.value(point)) else {
                connected = false;
                continue;
            };
            let x = if first == last {
                377.0
            } else {
                72.0 + 610.0 * (at.saturating_sub(first) as f64 / span).clamp(0.0, 1.0)
            };
            let y = 150.0 - 130.0 * (value / maximum).clamp(0.0, 1.0);
            let command = if connected { 'L' } else { 'M' };
            let _ = write!(path, "{command}{x:.2},{y:.2} ");
            if !connected {
                let _ = write!(
                    dots,
                    "<circle class=\"dot {}\" cx=\"{x:.2}\" cy=\"{y:.2}\" r=\"2.5\"/>",
                    line.class
                );
            }
            connected = true;
        }
        let _ = write!(
            out,
            "<path class=\"series {}\" d=\"{path}\"/>{dots}",
            line.class
        );
    }
    out.push_str("</svg><div class=\"legend\">");
    for line in series {
        let _ = write!(
            out,
            "<span><i class=\"swatch {}\"></i>{}</span>",
            line.class, line.label
        );
    }
    let _ = write!(
        out,
        "</div><p><small>{} to {}</small></p></section>",
        timestamp(Some(first)),
        timestamp(Some(last))
    );
}

fn alert_label(value: &Value) -> &'static str {
    match value.as_str() {
        Some("socketUtilizationPercent") => "Socket utilization (%)",
        Some("queueUtilizationPercent") => "Queue utilization (%)",
        Some("rejectedPerMinute") => "Rejected connections / min",
        Some("writeFailuresPerMinute") => "Write failures / min",
        Some("renewalFailuresPerMinute") => "Renewal failures / min",
        Some("processCpuPercent") => "Process CPU (%)",
        Some("processResidentBytes") => "Process resident memory (bytes)",
        Some("databaseFreeBytes") => "Database volume free (bytes)",
        Some("backupFreeBytes") => "Backup volume free (bytes)",
        Some("diagnosticsFreeBytes") => "Diagnostics volume free (bytes)",
        Some("backupCheckFailure") => "Backup check failure",
        _ => "Unknown rule",
    }
}

fn alert_state(value: &Value) -> (&'static str, &'static str) {
    match value.as_str() {
        Some("active") => ("Active", "active"),
        Some("normal") => ("Normal", ""),
        Some("disabled") => ("Disabled", "muted"),
        Some("insufficientData") => ("Insufficient data", "muted"),
        _ => ("Unknown", "muted"),
    }
}

fn render(driver: DatabaseDriver, report: &Observation) -> String {
    let now = report.now;
    let live = &report.live;
    let history = &report.history;
    let mut out = String::with_capacity(32 * 1024);
    let _ = write!(
        out,
        r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'"><title>Alera private Relay diagnostics</title><style>{STYLE}</style></head><body><main><div class="eyebrow">Alera private Relay / operator diagnostics</div><h1>Relay health &amp; history</h1><p>Read-only offline snapshot &middot; {} &middot; Exported {}. Re-export to refresh. No remote administration or network requests.</p><h2>Current observations</h2><p>Live: {} &middot; History: {}</p><div class="grid">"#,
        driver.as_str(),
        timestamp(Some(now)),
        state(&live["state"]),
        state(&history["state"])
    );
    metric(
        &mut out,
        "Live WebSockets",
        &integer(&live["liveWebSocketCount"]),
        "Registered runtime + mobile connections",
    );
    metric(
        &mut out,
        "Runtimes",
        &integer(&live["registeredRuntimes"]),
        "Currently registered",
    );
    metric(
        &mut out,
        "Ready mobile connections",
        &integer(&live["readyMobileConnections"]),
        "Completed peer handshake",
    );
    let utilization = |used: &str, limit: &str| {
        number(&live[used])
            .zip(number(&live[limit]))
            .filter(|(_, limit)| *limit > 0.0)
            .map(|(used, limit)| format!("{:.1}%", used * 100.0 / limit))
            .unwrap_or_else(|| "Unknown".into())
    };
    metric(
        &mut out,
        "Socket utilization",
        &utilization("occupiedSocketSlots", "socketLimit"),
        "Occupied / allowed sockets",
    );
    metric(
        &mut out,
        "Queue utilization",
        &utilization("chargedQueueBytes", "queueByteLimit"),
        "Charged / allowed bytes",
    );
    let success = number(&live["transport"]["admissionSuccessPercent"])
        .map(|n| format!("{n:.1}%"))
        .unwrap_or_else(|| "Unknown".into());
    metric(
        &mut out,
        "Admission success",
        &success,
        "Completed attempts since process start",
    );
    out.push_str("</div><section class=\"panel\"><h2>Local alert rules</h2><p>Requires three consecutive qualifying observations or intervals. Stale, restarted or missing observations do not report an active alert.</p><div class=\"scroll\"><table><thead><tr><th>Rule</th><th>Threshold</th><th>Status</th></tr></thead><tbody>");
    if let Some(alerts) = history["alerts"].as_array().filter(|a| !a.is_empty()) {
        for alert in alerts {
            let (label, class) = alert_state(&alert["state"]);
            let _ = write!(
                out,
                "<tr><td>{}</td><td>{}</td><td class=\"{class}\">{label}</td></tr>",
                alert_label(&alert["rule"]),
                integer(&alert["threshold"])
            );
        }
    } else {
        out.push_str("<tr><td colspan=\"3\">No alert observations.</td></tr>");
    }
    out.push_str("</tbody></table></div></section>");
    views::append_details(&mut out, &report.resources, &report.backups, history, live);
    out.push_str("<div class=\"charts\">");
    let samples = history["samples"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let s = |label, class, key, interval, divisor| Series {
        label,
        class,
        key,
        interval,
        divisor,
    };
    chart(
        &mut out,
        "Registered connections",
        "connections",
        samples,
        &[
            s("Runtimes", "a", "runtimes", false, 1.0),
            s("Mobiles", "b", "mobiles", false, 1.0),
            s("Ready mobiles", "c", "readyMobiles", false, 1.0),
        ],
        None,
    );
    chart(
        &mut out,
        "Capacity utilization",
        "%",
        samples,
        &[
            s("Sockets", "a", "socketPercent", false, 1.0),
            s("Queue bytes", "b", "queuePercent", false, 1.0),
        ],
        Some(100.0),
    );
    chart(
        &mut out,
        "Relay traffic",
        "KiB/s",
        samples,
        &[
            s("Received", "a", "receivedBytesPerSecond", true, 1024.0),
            s("Sent", "b", "sentBytesPerSecond", true, 1024.0),
        ],
        None,
    );
    chart(
        &mut out,
        "Connection and renewal failures",
        "events/min",
        samples,
        &[
            s("Rejected", "a", "rejectedPerMinute", true, 1.0),
            s("Write failures", "b", "writeFailuresPerMinute", true, 1.0),
            s(
                "Renewal failures",
                "c",
                "renewalFailuresPerMinute",
                true,
                1.0,
            ),
        ],
        None,
    );
    chart(
        &mut out,
        "Process CPU history",
        "% (100% = one logical core)",
        samples,
        &[s("CPU", "a", "resources.cpuPercent", false, 1.0)],
        None,
    );
    chart(
        &mut out,
        "Resident memory history",
        "MiB",
        samples,
        &[s(
            "Resident",
            "b",
            "resources.residentBytes",
            false,
            1048576.0,
        )],
        None,
    );
    chart(
        &mut out,
        "Available storage history",
        "GiB",
        samples,
        &[
            s(
                "Database",
                "a",
                "resources.databaseFreeBytes",
                false,
                1073741824.0,
            ),
            s(
                "Backup",
                "b",
                "resources.backupFreeBytes",
                false,
                1073741824.0,
            ),
            s(
                "Diagnostics",
                "c",
                "resources.diagnosticsFreeBytes",
                false,
                1073741824.0,
            ),
        ],
        None,
    );
    chart(
        &mut out,
        "Consecutive backup failures",
        "checks",
        samples,
        &[s(
            "Consecutive failures",
            "c",
            "backupScheduler.consecutiveFailures",
            false,
            1.0,
        )],
        None,
    );
    out.push_str("</div><footer>Aggregate-only local observations. Interval rates exclude process restarts and missing samples. Resource and backup histories are minute observations, not all intermediate events. Transport bytes exclude network framing and do not prove application delivery. Use the local operator CLI for account and device changes.</footer></main></body></html>");
    out
}

fn write_new(path: &Path, html: &str) -> anyhow::Result<()> {
    ensure!(
        path.extension()
            .and_then(|v| v.to_str())
            .is_some_and(|v| v.eq_ignore_ascii_case("html")),
        "dashboard requires a new .html path"
    );
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    live_diagnostics::private_directory(parent)?;
    match fs::symlink_metadata(path) {
        Ok(_) => anyhow::bail!("dashboard destination already exists"),
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let mut file = tempfile::Builder::new()
        .prefix(".dashboard-")
        .tempfile_in(parent)?;
    file.write_all(html.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist_noclobber(path)
        .context("publish dashboard without overwriting")?;
    Ok(())
}

pub(super) fn export(driver: DatabaseDriver, path: &Path, now: i64) -> anyhow::Result<()> {
    write_new(path, &render(driver, &Observation::read(driver, now)))
}

pub(super) fn terminal_frame(driver: DatabaseDriver, report: &Observation) -> String {
    views::terminal_frame(driver, report)
}

#[cfg(test)]
#[path = "private_diagnostics_dashboard_tests.rs"]
mod tests;
