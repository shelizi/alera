//! What the Host keeps about the lead's conversation, and what follows from it.
use super::lead_compaction_limits::Compaction;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub(super) const MAX_FAILURES: u32 = 3;

/// Longer after each failure.
pub(super) fn wait_after(failures: u32) -> Duration {
    Duration::minutes(5 * i64::from(failures.pow(2)))
}

/// What the apps are shown about a cache says that it ended.
pub(super) fn cache_expired(cache: &Value, now: DateTime<Utc>) -> bool {
    cache["keeping"] != true
        && cache["expiresAt"]
            .as_str()
            .and_then(|at| DateTime::parse_from_rfc3339(at).ok())
            .is_some_and(|at| at <= now)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Mode {
    Off,
    /// The user is shown a card and agrees to it.
    #[default]
    Remind,
    Auto,
}

/// Kept with the Host, so a restart forgets neither the counts nor a consent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Fresh {
    pub(super) mode: Mode,
    pub(super) compactions: u32,
    /// Of the context the conversation began with.
    pub(super) growth_percent: u32,
    /// Of the size at which the program compacts by itself.
    pub(super) fill_percent: u32,
    pub(super) chat: String,
    pub(super) native: Option<String>,
    pub(super) generation: String,
    /// How much of the count of that Agent process is in `total`.
    pub(super) counted: u32,
    pub(super) total: u32,
    pub(super) first_used: Option<u64>,
    /// The context before the latest automatic compactions.
    pub(super) recent: Vec<u64>,
    /// The model and settings `recent` was measured with.
    pub(super) basis: String,
    /// Compactions of the Agent process that belong to an earlier basis.
    pub(super) stale: u32,
    pub(super) after: Option<u64>,
    /// The user agreed to the next suitable moment.
    pub(super) approved: bool,
    pub(super) last_auto: Option<DateTime<Utc>>,
    pub(super) earlier: Vec<Value>,
    /// Automatic attempts that failed in a row.
    pub(super) failures: u32,
    pub(super) retry_after: Option<DateTime<Utc>>,
    /// Why the last attempt failed.
    pub(super) failure: Option<String>,
    /// So a second press of the button is the same one.
    pub(super) renewed_at: Option<DateTime<Utc>>,
}

impl Default for Fresh {
    fn default() -> Self {
        Self {
            mode: Mode::Remind,
            compactions: 20,
            growth_percent: 150,
            fill_percent: 85,
            chat: String::new(),
            native: None,
            generation: String::new(),
            counted: 0,
            total: 0,
            first_used: None,
            recent: Vec::new(),
            basis: String::new(),
            stale: 0,
            after: None,
            approved: false,
            last_auto: None,
            earlier: Vec::new(),
            failures: 0,
            retry_after: None,
            failure: None,
            renewed_at: None,
        }
    }
}

impl Fresh {
    pub(super) fn forget_conversation(&mut self) {
        self.generation.clear();
        self.counted = 0;
        self.total = 0;
        self.first_used = None;
        self.recent.clear();
        self.stale = 0;
        self.after = None;
        self.approved = false;
        self.recovered();
    }

    /// Waits longer after each failure, and gives up after a few.
    pub(super) fn failed(&mut self, now: DateTime<Utc>, why: String) {
        self.failures += 1;
        self.retry_after = Some(now + wait_after(self.failures));
        self.failure = Some(why);
    }

    /// The user did something, or it worked.
    pub(super) fn recovered(&mut self) {
        self.failures = 0;
        self.retry_after = None;
        self.failure = None;
    }

    pub(super) fn stopped(&self) -> bool {
        self.failures >= MAX_FAILURES
    }

    /// Why no automatic attempt is made now.
    pub(super) fn held_back(&self, now: DateTime<Utc>) -> Option<&'static str> {
        if self.stopped() {
            return Some("stopped");
        }
        self.retry_after
            .is_some_and(|at| now < at)
            .then_some("retryLater")
    }

    /// Adds what the Agent process saw. `live` is the status of the chat.
    pub(super) fn observe(&mut self, chat: &str, native: Option<&str>, live: Option<&Value>) {
        let other = self.chat != chat
            || matches!((&self.native, native), (Some(old), Some(new)) if old != new);
        if other {
            self.forget_conversation();
            self.chat = chat.to_owned();
            self.native = None;
        }
        if let Some(native) = native {
            self.native = Some(native.to_owned());
        }
        let Some(live) = live else { return };
        let generation = live["generation"].as_str().unwrap_or_default();
        if self.generation != generation {
            self.generation = generation.to_owned();
            self.counted = 0;
            self.stale = 0;
        }
        let seen = &live["compaction"];
        // What a process saw first is the start only before any compaction.
        if self.total == 0 {
            self.first_used = self.first_used.or(seen["firstUsed"].as_u64());
        }
        let count = seen["count"].as_u64().unwrap_or(0) as u32;
        if count > self.counted {
            self.total += count - self.counted;
            self.counted = count;
            let autos = seen["autos"].as_array().map_or(&[][..], Vec::as_slice);
            let fresh = count.saturating_sub(self.stale) as usize;
            let usable = &autos[autos.len().saturating_sub(fresh)..];
            if !usable.is_empty() {
                self.recent = usable.iter().filter_map(Value::as_u64).collect();
            }
            self.after = seen["after"].as_u64();
        } else if count > 0 {
            self.after = seen["after"].as_u64().or(self.after);
        }
    }

    /// What was measured with another model or setting says nothing now.
    pub(super) fn measured_with(&mut self, basis: String) {
        if self.basis != basis {
            self.basis = basis;
            self.recent.clear();
            self.stale = self.counted;
        }
    }

    /// Why it is time for a new conversation.
    pub(super) fn due(&self) -> Option<Value> {
        if self.total >= self.compactions {
            return Some(json!({"kind":"compactions","value":self.total}));
        }
        let (first, after) = (self.first_used?, self.after?);
        let percent = after.saturating_mul(100) / first.max(1);
        (self.total > 0 && percent >= u64::from(self.growth_percent))
            .then(|| json!({"kind":"growth","value":percent}))
    }

    /// Whether renewing now costs nothing extra: the context is about to be
    /// compacted, or the cache has to be built again anyway.
    pub(super) fn good_time(
        &self,
        usage: &Value,
        cache: &Value,
        program: Compaction,
        now: DateTime<Utc>,
    ) -> bool {
        let expired = cache_expired(cache, now);
        let full = usage["used"].as_u64().is_some_and(|used| {
            // Without automatic compaction only the window ends a conversation.
            let size = if program.automatic {
                self.recent.iter().copied().min().or(program.limit)
            } else {
                usage["size"].as_u64()
            };
            size.is_some_and(|size| {
                used.saturating_mul(100) >= size.saturating_mul(u64::from(self.fill_percent))
            })
        });
        full || expired
    }

    pub(super) fn auto_today(&self, now: DateTime<Utc>) -> bool {
        self.last_auto
            .is_some_and(|at| now - at < Duration::hours(24))
    }

    /// The Host renews by itself now, given that nothing else stands against it.
    pub(super) fn wants(&self, now: DateTime<Utc>) -> bool {
        if self.held_back(now).is_some() {
            return false;
        }
        match self.mode {
            Mode::Off => false,
            Mode::Remind => self.approved,
            Mode::Auto => self.due().is_some() && (self.approved || !self.auto_today(now)),
        }
    }
}
