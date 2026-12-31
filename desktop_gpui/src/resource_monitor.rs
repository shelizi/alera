//! Read-only projection of the Runtime Host resource sampler.
use serde::Deserialize;
use std::collections::HashSet;
use std::io;

/// Workspace of the terminals in the command dialogs of Alera. No tab is saved
/// for them because the dialog that opened one also ends it. The same id is in
/// `command_terminal_request.dart`.
const COMMAND_TERMINAL_WORKSPACE_ID: &str = "__alera_command_terminal__";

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
impl Snapshot {
    /// Unknown or incomplete Host data never authorizes session termination.
    pub fn orphan_session_ids(
        &self,
        saved_terminal_session_ids: Option<&HashSet<String>>,
    ) -> Option<Vec<String>> {
        if self.warming || self.processes.app.is_none() {
            return None;
        }
        let saved_terminal_session_ids = saved_terminal_session_ids?;
        let mut seen = HashSet::new();
        let mut orphans = Vec::new();
        for session in self.sessions.iter().filter(|session| session.running) {
            if session.workspace_id.is_empty()
                || session.tab_id.is_empty()
                || session.session_id.is_empty()
                || !seen.insert(session.session_id.as_str())
            {
                return None;
            }
            if session.workspace_id != COMMAND_TERMINAL_WORKSPACE_ID
                && !saved_terminal_session_ids.contains(&session.session_id)
            {
                orphans.push(session.session_id.clone());
            }
        }
        Some(orphans)
    }

    /// Recheck one exact Host identity against a complete resource sample and
    /// the Host-wide saved terminal tab inventory before exposing a close.
    pub fn session_is_orphan(
        &self,
        saved_terminal_session_ids: Option<&HashSet<String>>,
        workspace_id: &str,
        tab_id: &str,
        session_id: &str,
    ) -> Option<bool> {
        if !self.sessions.iter().any(|session| {
            session.running
                && session.workspace_id == workspace_id
                && session.tab_id == tab_id
                && session.session_id == session_id
        }) {
            return None;
        }
        Some(
            self.orphan_session_ids(saved_terminal_session_ids)?
                .iter()
                .any(|id| id == session_id),
        )
    }

    pub fn groups<'a>(&'a self, project: impl Fn(&str) -> Option<&'a str>, cpu: bool) -> Group<'a> {
        self.groups_excluding(project, cpu, &HashSet::new())
    }

    pub fn groups_excluding<'a>(
        &'a self,
        project: impl Fn(&str) -> Option<&'a str>,
        cpu: bool,
        excluded_session_ids: &HashSet<String>,
    ) -> Group<'a> {
        let mut root = Group::default();
        for session in self
            .sessions
            .iter()
            .filter(|s| {
                s.running
                    && s.workspace_id != COMMAND_TERMINAL_WORKSPACE_ID
                    && !excluded_session_ids.contains(&s.session_id)
            })
        {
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
    fn no_unclaimed_host_terminal_sessions_means_no_orphan_footer() {
        let snapshot = read(&fixture()).unwrap();
        let claims = HashSet::from(["s".to_owned()]);
        assert_eq!(snapshot.orphan_session_ids(Some(&claims)), Some(Vec::new()));
        assert_eq!(
            snapshot.session_is_orphan(Some(&claims), "w", "t", "s"),
            Some(false)
        );
    }

    #[test]
    fn a_terminal_in_a_command_dialog_is_no_orphan() {
        let mut value = fixture();
        let mut command = value["sessions"][0].clone();
        command["workspaceId"] = json!(COMMAND_TERMINAL_WORKSPACE_ID);
        command["sessionId"] = json!("command");
        value["sessions"].as_array_mut().unwrap().push(command);
        let snapshot = read(&value).unwrap();
        let claims = HashSet::new();
        assert_eq!(snapshot.orphan_session_ids(Some(&claims)), Some(vec!["s".to_owned()]));
        assert_eq!(
            snapshot.session_is_orphan(Some(&claims), COMMAND_TERMINAL_WORKSPACE_ID, "t", "command"),
            Some(false)
        );
        // It belongs to no project, so the list leaves it out.
        let tree = snapshot.groups(|_| None, false);
        assert_eq!(tree.children[""].children.keys().collect::<Vec<_>>(), [&"w"]);
    }

    #[test]
    fn a_host_tab_claim_from_another_window_prevents_orphan_termination() {
        let snapshot = read(&fixture()).unwrap();
        let saved_tabs_across_all_host_workspaces = HashSet::from(["s".to_owned()]);
        assert_eq!(
            snapshot.session_is_orphan(
                Some(&saved_tabs_across_all_host_workspaces),
                "w",
                "t",
                "s"
            ),
            Some(false)
        );
    }

    #[test]
    fn unknown_host_tab_inventory_cannot_authorize_session_termination() {
        let snapshot = read(&fixture()).unwrap();
        assert_eq!(snapshot.orphan_session_ids(None), None);
        assert_eq!(snapshot.session_is_orphan(None, "w", "t", "s"), None);
    }

    #[test]
    fn an_unclaimed_session_appears_as_an_orphan() {
        let snapshot = read(&fixture()).unwrap();
        let claims = HashSet::new();
        assert_eq!(
            snapshot.orphan_session_ids(Some(&claims)),
            Some(vec!["s".to_owned()])
        );
        assert_eq!(snapshot.session_is_orphan(Some(&claims), "w", "t", "s"), Some(true));
    }

    #[test]
    fn resource_manager_copy_exists_in_all_builtin_locales() {
        use crate::native_i18n::{tr, tr_message, UiLocale};
        for locale in UiLocale::ALL {
            for key in [
                "Memory",
                "Measuring resource usage",
                "No terminal sessions are running",
                "Unattributed Terminals",
                "Unknown Project",
                "Unknown Workspace",
                "Close Terminal Session",
                "Kill Orphan Terminal",
                "Kill All",
                "Close",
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
            let message = tr_message(
                locale,
                "Force-quits Terminal. Anything running in that terminal is lost.",
            );
            if locale != UiLocale::English {
                assert_ne!(
                    message,
                    "Force-quits Terminal. Anything running in that terminal is lost."
                );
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
