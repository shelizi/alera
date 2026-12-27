//! Keeps what both sides of a conversation know at one moment together, so a
//! Host that takes over continues from exactly there.
//!
//! The lines a translator makes for the program are not sent by themselves.
//! They leave with the state that remembers them, in one `Commit`.
use super::{restore, Outbox, Translator};
use crate::bot_worker::{Commit, WorkerSender};
use alera_core::management_acp::{ManagementConnection, ManagementProvider};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::VecDeque,
    sync::{Mutex, MutexGuard},
};
use tokio::sync::Notify;

/// Raise it when an older snapshot must not be continued. A Bot is then closed
/// and its conversation opened again.
const FORMAT: u32 = 1;

struct Entries {
    translator: Box<dyn Translator>,
    provider: ManagementProvider,
    connection: ManagementConnection,
    /// None for a program that ends with this Host.
    worker: Option<WorkerSender>,
    /// The last line of the program the translator read.
    read: u64,
    /// Lines of the Host the translator read.
    taken: u64,
    /// Lines made for the Host, and those it did not confirm yet.
    given: u64,
    unread: VecDeque<Value>,
    input: Vec<u8>,
    /// While a conversation opens there is no state worth keeping.
    direct: bool,
    /// What was kept last, to say nothing when nothing changed.
    kept: Vec<u8>,
    kept_sent: u64,
}

pub(crate) struct Ledger {
    entries: Mutex<Entries>,
    changed: Notify,
}

#[derive(Serialize, Deserialize)]
struct Snapshot {
    format: u32,
    provider: ManagementProvider,
    connection: ManagementConnection,
    translator: Value,
    read: u64,
    taken: u64,
    given: u64,
    unread: VecDeque<Value>,
    /// Of the conversation above, which only it can read.
    above: Value,
}

/// How far the conversation above is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Progress {
    pub(crate) sent: u64,
    pub(crate) received: u64,
}

pub(crate) struct Restored {
    pub(crate) ledger: Ledger,
    pub(crate) provider: ManagementProvider,
    pub(crate) connection: ManagementConnection,
    pub(crate) progress: Progress,
    pub(crate) above: Value,
}

impl Ledger {
    pub(super) fn new(
        translator: Box<dyn Translator>,
        provider: ManagementProvider,
        connection: ManagementConnection,
    ) -> Self {
        Self {
            entries: Mutex::new(Entries {
                translator,
                provider,
                connection,
                worker: None,
                read: 0,
                taken: 0,
                given: 0,
                unread: VecDeque::new(),
                input: Vec::new(),
                direct: true,
                kept: Vec::new(),
                kept_sent: 0,
            }),
            changed: Notify::new(),
        }
    }

    /// None when another version wrote it and it cannot be continued.
    pub(crate) fn restore(snapshot: &[u8], worker: WorkerSender) -> Option<Restored> {
        let saved: Snapshot = serde_json::from_slice(snapshot).ok()?;
        if saved.format != FORMAT {
            return None;
        }
        let translator = restore(saved.provider, saved.connection, saved.translator)?;
        let received = saved.given.checked_sub(saved.unread.len() as u64)?;
        Some(Restored {
            provider: saved.provider,
            connection: saved.connection,
            progress: Progress {
                sent: saved.taken,
                received,
            },
            above: saved.above,
            ledger: Self {
                entries: Mutex::new(Entries {
                    translator,
                    provider: saved.provider,
                    connection: saved.connection,
                    worker: Some(worker),
                    read: saved.read,
                    taken: saved.taken,
                    given: saved.given,
                    unread: saved.unread,
                    input: Vec::new(),
                    direct: false,
                    kept: snapshot.to_vec(),
                    kept_sent: saved.taken,
                }),
                changed: Notify::new(),
            },
        })
    }

    fn entries(&self) -> MutexGuard<'_, Entries> {
        self.entries.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub(super) fn use_worker(&self, worker: WorkerSender) {
        self.entries().worker = Some(worker);
    }

    /// What the last Host was given but did not get to.
    pub(super) fn unread(&self) -> Vec<Value> {
        self.entries().unread.iter().cloned().collect()
    }

    pub(super) fn has_worker(&self) -> bool {
        self.entries().worker.is_some()
    }

    fn step(&self, translate: impl FnOnce(&mut Entries, &mut Outbox)) -> Outbox {
        let mut out = Outbox::default();
        let mut entries = self.entries();
        translate(&mut entries, &mut out);
        out.to_client = std::mem::take(&mut out.to_client)
            .into_iter()
            .map(super::bridge::fit)
            .collect();
        entries.given += out.to_client.len() as u64;
        if entries.worker.is_some() {
            entries.unread.extend(out.to_client.iter().cloned());
            // In the same step, or a state without its answer could be kept.
            entries.keep_input(&std::mem::take(&mut out.to_agent));
        }
        drop(entries);
        self.changed.notify_waiters();
        out
    }

    pub(super) fn client(&self, line: Value) -> Outbox {
        self.step(|entries, out| {
            entries.taken += 1;
            entries.translator.client(line, out);
        })
    }

    pub(super) fn agent(&self, number: u64, line: Option<Value>) -> Outbox {
        self.step(|entries, out| {
            entries.read = number;
            if let Some(line) = line {
                entries.translator.agent(line, out);
            }
        })
    }

    /// For what came before the Worker did.
    pub(super) fn accept(&self, lines: Vec<Value>) {
        if !lines.is_empty() {
            self.entries().keep_input(&lines);
            self.changed.notify_waiters();
        }
    }

    pub(super) fn ended(&self) -> Outbox {
        self.step(|entries, out| entries.translator.ended(out))
    }

    /// While `direct`, lines leave at once and nothing is remembered.
    pub(crate) fn set_direct(&self, direct: bool) {
        let mut entries = self.entries();
        entries.direct = direct;
        entries.keep_input(&[]);
    }

    /// Resolves when the program is owed an answer nobody above asked for.
    pub(crate) async fn owes_input(&self) {
        loop {
            let changed = self.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if !self.entries().input.is_empty() {
                return;
            }
            changed.await;
        }
    }

    /// Whether something was said that is not kept yet.
    pub(crate) fn is_behind(&self, sent: u64) -> bool {
        let entries = self.entries();
        !entries.input.is_empty() || entries.kept_sent != sent
    }

    /// Call only when everything that was received is part of `above`.
    pub(crate) async fn keep(&self, progress: Progress, busy: bool, above: Value) {
        loop {
            let changed = self.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            // What was just sent must be known to the translator too.
            if self.entries().taken >= progress.sent {
                break;
            }
            changed.await;
        }
        let mut entries = self.entries();
        let Some(worker) = entries.worker.clone() else {
            return;
        };
        let open = entries.given.saturating_sub(progress.received) as usize;
        entries.kept_sent = progress.sent;
        while entries.unread.len() > open {
            entries.unread.pop_front();
        }
        let snapshot = serde_json::to_vec(&Snapshot {
            format: FORMAT,
            provider: entries.provider,
            connection: entries.connection,
            translator: entries.translator.save(),
            read: entries.read,
            taken: entries.taken,
            given: entries.given,
            unread: entries.unread.clone(),
            above,
        });
        let Ok(snapshot) = snapshot else { return };
        if snapshot == entries.kept && entries.input.is_empty() {
            return;
        }
        entries.kept.clone_from(&snapshot);
        worker.commit(Commit {
            through: entries.read,
            busy,
            snapshot,
            input: std::mem::take(&mut entries.input),
        });
    }
}

impl Entries {
    fn keep_input(&mut self, lines: &[Value]) {
        for line in lines {
            if serde_json::to_writer(&mut self.input, line).is_ok() {
                self.input.push(b'\n');
            }
        }
        if let Some(worker) = self.worker.as_ref().filter(|_| self.direct) {
            if !self.input.is_empty() {
                worker.write(std::mem::take(&mut self.input));
            }
        }
    }
}
