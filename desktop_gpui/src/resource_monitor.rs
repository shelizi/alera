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
    } else {
        format!("{:.1} MiB", n as f64 / 1048576.)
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
    fn cpu_share_and_history() {
        let s = read(&fixture()).unwrap();
        assert_eq!(s.totals.cpu(&s), Some(25.));
        assert_eq!(s.processes.app.unwrap().usage.trend(), "▁▄█");
        assert!(!s.sessions[0].measured);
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
