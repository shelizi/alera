//! Read-only projection of the Runtime Host resource sampler.
use serde::Deserialize;
use std::io;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub collected_at: i64,
    pub warming: bool,
    pub host: Machine,
    pub processes: Processes,
    pub totals: Usage,
    pub sessions: Vec<Session>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Machine {
    pub cpu_core_count: u32,
    pub used_memory_bytes: u64,
    pub total_memory_bytes: u64,
}
#[derive(Debug, Deserialize)]
pub struct Processes {
    pub app: Option<Process>,
    pub host: Option<Process>,
}
#[derive(Debug, Deserialize)]
pub struct Process {
    pub pid: u32,
    #[serde(flatten)]
    pub usage: Usage,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub workspace_id: String,
    pub session_id: String,
    pub tab_id: String,
    pub running: bool,
    pub measured: bool,
    pub shell_pid: Option<u32>,
    #[serde(flatten)]
    pub usage: Usage,
}
#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub cpu_percent: f64,
    pub memory_bytes: u64,
    #[serde(default)]
    pub process_count: u32,
    #[serde(default)]
    pub history: Vec<u64>,
}
impl Usage {
    pub fn cpu(&self, s: &Snapshot) -> Option<f64> {
        (!s.warming && s.host.cpu_core_count > 0)
            .then(|| self.cpu_percent / f64::from(s.host.cpu_core_count))
    }
    pub fn trend(&self) -> String {
        let Some(&max) = self.history.iter().max() else {
            return String::new();
        };
        let min = *self.history.iter().min().unwrap();
        let bars = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
        self.history
            .iter()
            .map(|&v| bars[((v - min) as u128 * 7 / (max - min).max(1) as u128) as usize])
            .collect()
    }
}
pub fn memory(n: u64) -> String {
    if n >= 1 << 30 {
        format!("{:.2} GiB", n as f64 / 1073741824.)
    } else if n >= 1 << 20 {
        format!("{:.1} MiB", n as f64 / 1048576.)
    } else {
        format!("{} KiB", (n as f64 / 1024.).round() as u64)
    }
}
pub fn parse(bytes: &[u8], pid: u32) -> io::Result<Snapshot> {
    let snapshot: Snapshot = serde_json::from_slice(bytes)?;
    let bad = |u: &Usage| u.cpu_percent < 0. || u.history.len() > 60;
    if snapshot.collected_at <= 0
        || snapshot.host.used_memory_bytes > snapshot.host.total_memory_bytes
        || bad(&snapshot.totals)
        || snapshot.sessions.iter().any(|s| bad(&s.usage))
        || [&snapshot.processes.app, &snapshot.processes.host]
            .into_iter()
            .flatten()
            .any(|p| bad(&p.usage))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid resource snapshot",
        ));
    }
    // A cached sweep may still describe a different frontend. Its totals include that app.
    if snapshot
        .processes
        .app
        .as_ref()
        .is_some_and(|p| p.pid != pid)
        || (!snapshot.warming && snapshot.processes.app.is_none())
    {
        return Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "Awaiting current app sample",
        ));
    }
    Ok(snapshot)
}

/// How long an earlier complete reading may stand in for one the Host cannot
/// give right now. It covers the slow poll of a closed panel plus a retry.
pub const SAMPLE_GRACE: std::time::Duration = std::time::Duration::from_secs(30);

/// Whether the reading on screen should outlive this answer.
///
/// The Host keeps one snapshot for one frontend, so a poll from another
/// frontend drops it and the next answer here is a warming placeholder. That
/// gap, or one slow request, is no reason to blank the panel. A Host that is
/// gone is.
pub fn keep_previous(
    previous: Option<(&Snapshot, std::time::Duration)>,
    next: &io::Result<Snapshot>,
) -> bool {
    let Some((previous, age)) = previous else {
        return false;
    };
    age < SAMPLE_GRACE
        && previous.processes.app.is_some()
        && match next {
            Ok(next) => next.processes.app.is_none() || (next.warming && !previous.warming),
            Err(error) => error.kind() != io::ErrorKind::NotConnected,
        }
}

#[cfg(windows)]
pub fn creation() -> Option<u64> {
    use windows::Win32::{
        Foundation::FILETIME,
        System::Threading::{GetCurrentProcess, GetProcessTimes},
    };
    let (mut start, mut end, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // The current process pseudo-handle is borrowed. All four outputs remain alive for the call.
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut start,
            &mut end,
            &mut kernel,
            &mut user,
        )
    }
    .ok()?;
    Some((u64::from(start.dwHighDateTime) << 32) | u64::from(start.dwLowDateTime))
}
#[cfg(not(windows))]
pub fn creation() -> Option<u64> {
    None
}

#[derive(Default)]
pub struct Group<'a> {
    pub usage: Usage,
    pub measured: bool,
    pub children: std::collections::BTreeMap<&'a str, Group<'a>>,
    pub sessions: Vec<&'a Session>,
}
impl<'a> Group<'a> {
    fn add(&mut self, s: &Session) {
        if s.measured {
            self.measured = true;
            self.usage.cpu_percent += s.usage.cpu_percent;
            self.usage.memory_bytes = self.usage.memory_bytes.saturating_add(s.usage.memory_bytes);
            self.usage.process_count = self
                .usage
                .process_count
                .saturating_add(s.usage.process_count);
        }
    }
    pub fn sorted(&self, cpu: bool) -> Vec<(&'a str, &Group<'a>)> {
        let mut rows: Vec<_> = self.children.iter().map(|(&id, g)| (id, g)).collect();
        rows.sort_by(|(_, a), (_, b)| rank(a.measured, &a.usage, b.measured, &b.usage, cpu));
        rows
    }
}
fn rank(a: bool, x: &Usage, b: bool, y: &Usage, cpu: bool) -> std::cmp::Ordering {
    b.cmp(&a).then_with(|| {
        if cpu {
            y.cpu_percent.total_cmp(&x.cpu_percent)
        } else {
            y.memory_bytes.cmp(&x.memory_bytes)
        }
    })
}
#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PersistedTerminalCounts {
    kind: String,
    workspace: String,
    pub claimed: usize,
    pub unclaimed: usize,
}

impl PersistedTerminalCounts {
    pub fn parse(value: serde_json::Value, workspace: &str) -> Option<Self> {
        let counts: Self = serde_json::from_value(value).ok()?;
        (counts.kind == "nativeTerminalClaimsV1"
            && counts.workspace == workspace
            && counts.claimed.checked_add(counts.unclaimed)? <= 256)
            .then_some(counts)
    }
}

#[derive(Default)]
pub struct PersistedTerminalCheck {
    pending: bool,
    result: Option<(
        (u64, String),
        Option<PersistedTerminalCounts>,
        std::time::Instant,
    )>,
}

impl PersistedTerminalCheck {
    pub fn reset(&mut self) {
        self.result = None;
    }

    pub fn pending(&self) -> bool {
        self.pending
    }

    pub fn start(&mut self) -> bool {
        if self.pending {
            return false;
        }
        self.reset();
        self.pending = true;
        true
    }

    pub fn finish(
        &mut self,
        request: (u64, String),
        current: Option<&(u64, String)>,
        same_panel: bool,
        counts: Option<PersistedTerminalCounts>,
        now: std::time::Instant,
    ) {
        self.pending = false;
        if same_panel && current == Some(&request) {
            self.result = Some((request, counts, now));
        }
    }

    pub fn latest(
        &self,
        current: Option<&(u64, String)>,
        now: std::time::Instant,
    ) -> Option<Option<&PersistedTerminalCounts>> {
        let (scope, counts, checked) = self.result.as_ref()?;
        (current == Some(scope)
            && now.saturating_duration_since(*checked) < std::time::Duration::from_secs(15))
        .then_some(counts.as_ref())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct WindowTabAssessment {
    pub open: usize,
    pub not_open: usize,
}

impl Snapshot {
    /// A missing local tab is not proof that a session is orphaned globally.
    pub fn window_tabs<'a>(
        &'a self,
        workspace: &str,
        open_tabs: impl IntoIterator<Item = (&'a str, &'a str, &'a str)>,
    ) -> Option<WindowTabAssessment> {
        if self.warming || workspace.is_empty() || self.processes.app.is_none() {
            return None;
        }
        let open_tabs: std::collections::HashSet<_> = open_tabs.into_iter().collect();
        let mut seen = std::collections::HashMap::new();
        let mut result = WindowTabAssessment {
            open: 0,
            not_open: 0,
        };
        for session in self.sessions.iter().filter(|session| {
            session.running
                && session.workspace_id == workspace
                && !session.session_id.is_empty()
                && !session.tab_id.is_empty()
        }) {
            let identity = (
                session.workspace_id.as_str(),
                session.tab_id.as_str(),
                session.session_id.as_str(),
            );
            if let Some(previous_tab) = seen.insert(identity.2, identity.1) {
                if previous_tab != identity.1 {
                    return None;
                }
                continue;
            }
            if open_tabs.contains(&identity) {
                result.open += 1;
            } else {
                result.not_open += 1;
            }
        }
        Some(result)
    }

    pub fn groups<'a>(&'a self, project: impl Fn(&str) -> Option<&'a str>, cpu: bool) -> Group<'a> {
        let mut root = Group::default();
        for session in self.sessions.iter().filter(|s| s.running) {
            let parent = root
                .children
                .entry(project(&session.workspace_id).unwrap_or(""))
                .or_default();
            parent.add(session);
            let ws = parent.children.entry(&session.workspace_id).or_default();
            ws.add(session);
            ws.sessions.push(session);
        }
        for p in root.children.values_mut() {
            for w in p.children.values_mut() {
                w.sessions.sort_by(|a, b| {
                    rank(a.measured, &a.usage, b.measured, &b.usage, cpu)
                        .then_with(|| a.session_id.cmp(&b.session_id))
                });
            }
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    fn fixture() -> Value {
        json!({"collectedAt":1,"warming":false,"host":{"cpuCoreCount":8,"usedMemoryBytes":100,"totalMemoryBytes":200},"processes":{"app":{"pid":11,"memoryBytes":10,"cpuPercent":200.0,"history":[2,4,6]},"host":null},"totals":{"cpuPercent":200.0,"memoryBytes":10},"sessions":[{"workspaceId":"w","sessionId":"s","tabId":"t","measured":false,"running":true,"shellPid":null,"cpuPercent":0.0,"memoryBytes":0}]})
    }
    fn read(v: &Value) -> io::Result<Snapshot> {
        parse(&serde_json::to_vec(v).unwrap(), 11)
    }
    #[test]
    fn aggregates_only_measured_running_sessions() {
        let mut v = fixture();
        let mut row = v["sessions"][0].clone();
        row["measured"] = json!(true);
        row["memoryBytes"] = json!(80);
        row["sessionId"] = json!("b");
        v["sessions"].as_array_mut().unwrap().push(row.clone());
        row["running"] = json!(false);
        v["sessions"].as_array_mut().unwrap().push(row);
        let s = read(&v).unwrap();
        let tree = s.groups(|_| Some("project"), false);
        let group = &tree.children["project"];
        assert_eq!(group.usage.memory_bytes, 80);
        assert_eq!(group.children["w"].sessions.len(), 2);
        assert!(group.children["w"].sessions[0].measured);
        let unknown = s.groups(|_| None, true);
        assert!(unknown.children.contains_key(""));
    }
    #[test]
    fn window_assessment_requires_exact_live_workspace_tab_and_session() {
        let mut v = fixture();
        let matching = v["sessions"][0].clone();
        let mut unclaimed = matching.clone();
        unclaimed["sessionId"] = json!("replacement");
        let mut other_workspace = matching.clone();
        other_workspace["workspaceId"] = json!("other");
        let mut stopped = matching.clone();
        stopped["sessionId"] = json!("stopped");
        stopped["running"] = json!(false);
        v["sessions"] = json!([
            matching.clone(),
            matching,
            unclaimed,
            other_workspace,
            stopped
        ]);
        let snapshot = read(&v).unwrap();
        assert_eq!(
            snapshot.window_tabs("w", [("w", "t", "s"), ("old", "t", "replacement")]),
            Some(WindowTabAssessment {
                open: 1,
                not_open: 1
            })
        );
        assert_eq!(
            snapshot.window_tabs("w", [("w", "other-tab", "s")]),
            Some(WindowTabAssessment {
                open: 0,
                not_open: 2
            })
        );
        assert_eq!(
            snapshot.window_tabs("empty", []),
            Some(WindowTabAssessment {
                open: 0,
                not_open: 0
            })
        );
        v["warming"] = json!(true);
        assert!(read(&v).unwrap().window_tabs("w", []).is_none());
    }

    #[test]
    fn saved_claim_snapshot_rejects_wrong_scope_or_shape_and_expires() {
        use std::time::{Duration, Instant};
        let response =
            json!({"kind":"nativeTerminalClaimsV1","workspace":"one","claimed":2,"unclaimed":1});
        let scope = (1, "one".into());
        let other = (2, "one".into());
        let now = Instant::now();
        assert!(PersistedTerminalCounts::parse(response.clone(), "two").is_none());
        for (key, value) in [
            ("claimed", json!(257)),
            ("unclaimed", json!(-1)),
            ("kind", json!("future")),
            ("pid", json!(123)),
        ] {
            let mut bad = response.clone();
            bad[key] = value;
            assert!(PersistedTerminalCounts::parse(bad, "one").is_none());
        }
        let mut check = PersistedTerminalCheck::default();
        assert!(check.start());
        assert!(!check.start());
        check.finish(
            scope.clone(),
            Some(&other),
            true,
            PersistedTerminalCounts::parse(response.clone(), "one"),
            now,
        );
        assert!(check.latest(Some(&other), now).is_none());
        assert!(check.start());
        check.finish(
            scope.clone(),
            Some(&scope),
            false,
            PersistedTerminalCounts::parse(response.clone(), "one"),
            now,
        );
        assert!(check.latest(Some(&scope), now).is_none());
        assert!(check.start());
        check.finish(
            scope.clone(),
            Some(&scope),
            true,
            PersistedTerminalCounts::parse(response, "one"),
            now,
        );
        assert_eq!(
            check.latest(Some(&scope), now).flatten().unwrap().claimed,
            2
        );
        assert!(check.latest(Some(&other), now).is_none());
        assert!(check
            .latest(Some(&scope), now + Duration::from_secs(15))
            .is_none());
        assert!(check.start());
        check.finish(scope.clone(), Some(&scope), true, None, now);
        assert_eq!(check.latest(Some(&scope), now), Some(None));
        check.reset();
        assert!(check.latest(Some(&scope), now).is_none());
    }

    #[test]
    fn resource_assessment_copy_exists_in_all_builtin_locales() {
        use crate::native_i18n::{tr, UiLocale};
        for locale in UiLocale::ALL {
            for key in [
                "Terminal tabs in this workspace",
                "Open in this window",
                "Not open in this window",
                "Sessions may still be open in another window or app.",
                "Terminal tab assessment unavailable",
                "Checking saved terminal links…",
                "With a saved tab link",
                "Without a saved tab link",
                "Saved terminal links unavailable",
                "Check the Host for saved terminal tab links.",
                "Saved terminal links (Host)",
                "No saved link does not mean the session is orphaned.",
                "Check saved links",
                "Memory",
                "Measuring resource usage",
                "No terminal sessions are running",
                "Unattributed Terminals",
                "Total CPU across Alera and every terminal it spawned, as a share of everything this machine can run at once.",
                "Resident memory of Alera, the runtime host, and every terminal process.",
                "Share of the machine memory these processes hold.",
                "Sort by CPU",
                "Sort by Memory",
                "of RAM",
            ] {
                let translated = tr(locale, key);
                assert!(!translated.is_empty());
                if locale != UiLocale::English {
                    assert_ne!(translated, key);
                }
            }
        }
    }

    #[test]
    fn cpu_share_and_history() {
        let s = read(&fixture()).unwrap();
        assert_eq!(s.totals.cpu(&s), Some(25.));
        assert_eq!(s.processes.app.unwrap().usage.trend(), "▁▄█");
        assert!(!s.sessions[0].measured);
        assert_eq!(memory(0), "0 KiB");
        assert_eq!(memory(1536), "2 KiB");
        assert_eq!(memory(5 * (1 << 20)), "5.0 MiB");
        assert_eq!(memory(2 * (1 << 30)), "2.00 GiB");
    }
    #[test]
    fn a_gap_in_host_samples_keeps_the_last_complete_reading() {
        use std::time::Duration;
        let previous = read(&fixture()).unwrap();
        let recent = Some((&previous, Duration::from_secs(16)));
        let mut placeholder = fixture();
        placeholder["warming"] = json!(true);
        placeholder["processes"]["app"] = Value::Null;
        placeholder["sessions"] = json!([]);
        assert!(keep_previous(recent, &read(&placeholder)));
        assert!(!keep_previous(None, &read(&placeholder)));
        assert!(!keep_previous(Some((&previous, SAMPLE_GRACE)), &read(&placeholder)));

        let mut other_app = fixture();
        other_app["processes"]["app"]["pid"] = json!(12);
        assert!(keep_previous(recent, &read(&other_app)));
        assert!(keep_previous(recent, &Err(io::ErrorKind::TimedOut.into())));
        assert!(!keep_previous(recent, &Err(io::ErrorKind::NotConnected.into())));
        assert!(!keep_previous(recent, &read(&fixture())));

        // While CPU is still warming up, newer memory readings are better.
        let mut warming = fixture();
        warming["warming"] = json!(true);
        assert!(keep_previous(recent, &read(&warming)));
        let warming_previous = read(&warming).unwrap();
        assert!(!keep_previous(
            Some((&warming_previous, Duration::ZERO)),
            &read(&warming)
        ));
    }

    #[test]
    fn missing_cpu_is_not_zero() {
        for field in ["warming", "cores"] {
            let mut v = fixture();
            if field == "warming" {
                v["warming"] = json!(true)
            } else {
                v["host"]["cpuCoreCount"] = json!(0)
            }
            let s = read(&v).unwrap();
            assert_eq!(s.totals.cpu(&s), None);
        }
    }
    #[test]
    fn rejects_other_app_and_invalid_samples() {
        let mut v = fixture();
        v["processes"]["app"]["pid"] = json!(12);
        assert_eq!(read(&v).unwrap_err().kind(), io::ErrorKind::WouldBlock);
        let mut v = fixture();
        v["sessions"][0]["history"] = json!(vec![0; 61]);
        assert!(read(&v).is_err());
        assert!(parse(b"{}", 11).is_err());
    }
    #[test]
    fn warming_and_flat_history() {
        let mut v = fixture();
        v["warming"] = json!(true);
        v["processes"]["app"] = Value::Null;
        assert!(read(&v).is_ok());
        let mut v = fixture();
        v["processes"]["app"]["history"] = json!([u64::MAX, u64::MAX]);
        assert_eq!(read(&v).unwrap().processes.app.unwrap().usage.trend(), "▁▁");
    }
}
