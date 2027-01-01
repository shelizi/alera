//! Lists of assignments that the Host asks for on every tick and every page.
//! Each row holds a long task and report, so a list is read again only after
//! the table changed. Triggers count the changes, whoever writes them.
use super::{bot_assignment_models::BotAssignment, RuntimeStore};
use anyhow::Result;
use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

pub(super) const ASSIGNMENT_CHANGE_SCHEMA: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS botAssignmentChanges (id INTEGER PRIMARY KEY CHECK(id=1), version INTEGER NOT NULL)",
    "INSERT OR IGNORE INTO botAssignmentChanges(id,version) VALUES(1,0)",
    "CREATE TRIGGER IF NOT EXISTS botAssignmentAdded AFTER INSERT ON botAssignments BEGIN UPDATE botAssignmentChanges SET version=version+1; END",
    "CREATE TRIGGER IF NOT EXISTS botAssignmentChanged AFTER UPDATE ON botAssignments BEGIN UPDATE botAssignmentChanges SET version=version+1; END",
    "CREATE TRIGGER IF NOT EXISTS botAssignmentRemoved AFTER DELETE ON botAssignments BEGIN UPDATE botAssignmentChanges SET version=version+1; END",
];

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum AssignmentList {
    Open,
    WithTerminal,
    OfBot(String),
}

impl AssignmentList {
    fn name(&self) -> &'static str {
        match self {
            Self::Open => "assignments.open",
            Self::WithTerminal => "assignments.withTerminal",
            Self::OfBot(_) => "assignments.ofBot",
        }
    }
}

#[derive(Default)]
struct Kept {
    version: i64,
    lists: HashMap<AssignmentList, Arc<Vec<BotAssignment>>>,
}

#[derive(Clone, Default)]
pub(super) struct AssignmentReads(Arc<Mutex<Kept>>);

impl AssignmentReads {
    fn lock(&self) -> MutexGuard<'_, Kept> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn known(&self, version: i64, list: &AssignmentList) -> Option<Arc<Vec<BotAssignment>>> {
        let mut kept = self.lock();
        if kept.version != version {
            kept.version = version;
            kept.lists.clear();
        }
        kept.lists.get(list).cloned()
    }

    /// Not kept when somebody saw a later change while this was read.
    fn keep(&self, version: i64, list: AssignmentList, rows: Arc<Vec<BotAssignment>>) {
        let mut kept = self.lock();
        if kept.version == version {
            kept.lists.insert(list, rows);
        }
    }
}

fn long_texts(item: &BotAssignment) -> usize {
    item.task.len()
        + item.report.as_ref().map_or(0, String::len)
        + item.accepted_evidence.as_ref().map_or(0, String::len)
        + item.last_error.as_ref().map_or(0, String::len)
}

impl RuntimeStore {
    pub(super) async fn kept_assignments(
        &self,
        list: AssignmentList,
        read: impl Future<Output = Result<Vec<BotAssignment>>>,
    ) -> Result<Vec<BotAssignment>> {
        // Before the rows: a change between the two reads is then seen next time.
        let version: i64 =
            sqlx::query_scalar("SELECT version FROM botAssignmentChanges WHERE id=1")
                .fetch_one(self.pool())
                .await?;
        if let Some(rows) = self.assignment_reads.known(version, &list) {
            return Ok(rows.to_vec());
        }
        let rows = Arc::new(read.await?);
        self.read_tally
            .note(list.name(), rows.iter().map(long_texts).sum());
        self.assignment_reads.keep(version, list, rows.clone());
        Ok(rows.to_vec())
    }
}

#[cfg(test)]
#[path = "assignment_read_cache_tests.rs"]
mod tests;
