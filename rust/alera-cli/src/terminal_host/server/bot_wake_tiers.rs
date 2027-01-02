//! How long each notice of the lead may wait. The first that has to leave
//! takes all others along, so the lead is woken once for them.
use alera_core::runtime::{
    BotReminder, BotReminderKind, BotWake, BotWakeCause, LeadReportDelay, QuotaThresholdAlert,
};
use chrono::{DateTime, Duration, Utc};
use std::collections::{HashMap, HashSet};

/// Urgent notices retain the short collection window for workers ending together.
const COLLECT_FOR: Duration = Duration::seconds(10);
/// What the user did at a Terminal is often followed by the report about it,
/// and one message for both costs one turn.
const TYPED_FOR: Duration = Duration::minutes(2);
/// A notice that wakes nobody goes alone only after this long without another.
const HELD_FOR: Duration = Duration::hours(24);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::terminal_host::server) enum Tier {
    /// The lead has to act, or the user waits.
    Now,
    /// Collected with what else comes in the next minutes.
    Merge,
    /// Goes with the next message to the lead.
    Hold,
}

/// What decides the tiers besides the notice itself.
#[derive(Clone, Default)]
pub(in crate::terminal_host::server) struct LeadView {
    pub(in crate::terminal_host::server) is_lead: bool,
    pub(in crate::terminal_host::server) delay: LeadReportDelay,
    /// Other work of the Bot still runs, so a report has company to wait for.
    pub(in crate::terminal_host::server) others_running: bool,
    /// As many reports wait as the user allows.
    pub(in crate::terminal_host::server) reports_full: bool,
    /// Work that an open todo waits for.
    pub(in crate::terminal_host::server) todo_waits: HashSet<String>,
    /// Answers that only say a message was read, by wake.
    pub(in crate::terminal_host::server) acks: HashSet<String>,
    /// Work on another computer, by its command.
    pub(in crate::terminal_host::server) remote: HashMap<String, Tier>,
}

impl LeadView {
    pub(in crate::terminal_host::server) fn report_tier(&self, assignment: &str) -> Tier {
        if !self.delay.combine_reports
            || !self.others_running
            || self.reports_full
            || self.todo_waits.contains(assignment) && self.delay.todo_now
        {
            Tier::Now
        } else {
            Tier::Merge
        }
    }

    pub(in crate::terminal_host::server) fn wake_tier(&self, wake: &BotWake) -> Tier {
        if wake.hurried {
            return Tier::Now;
        }
        match wake.cause {
            BotWakeCause::Reported => self.report_tier(&wake.assignment_id),
            BotWakeCause::Answered if self.acks.contains(&wake.id) => Tier::Hold,
            BotWakeCause::Progress => Tier::Hold,
            BotWakeCause::Answered
            | BotWakeCause::Shared
            | BotWakeCause::Unaccepted
            | BotWakeCause::LongRunning
            | BotWakeCause::Undelivered
            | BotWakeCause::UserTyped
            | BotWakeCause::TerminalAnswered
            | BotWakeCause::UnconfirmedInput => Tier::Merge,
            BotWakeCause::NeedsInput
            | BotWakeCause::Failed
            | BotWakeCause::Lost
            | BotWakeCause::Uncertain
            | BotWakeCause::Stalled
            | BotWakeCause::Interrupted
            | BotWakeCause::CheckRequested
            | BotWakeCause::QuotaPaused
            | BotWakeCause::QuotaMenuOpen
            | BotWakeCause::HandedOverResumed => Tier::Now,
        }
    }

    pub(in crate::terminal_host::server) fn reminder_tier(&self, reminder: &BotReminder) -> Tier {
        match reminder.kind {
            BotReminderKind::Schedule | BotReminderKind::PeerWork => Tier::Now,
            BotReminderKind::MergeBatch if !self.others_running => Tier::Now,
            BotReminderKind::RemoteWork => self
                .remote
                .get(&reminder.ref_id)
                .copied()
                .unwrap_or(Tier::Merge),
            BotReminderKind::MergeBatch
            | BotReminderKind::IdleDispatch
            | BotReminderKind::DiskSpace => Tier::Merge,
            BotReminderKind::Todo => Tier::Hold,
        }
    }

    fn wait(&self, tier: Tier) -> Duration {
        match tier {
            Tier::Now => COLLECT_FOR,
            Tier::Merge => Duration::minutes(self.delay.merge_minutes).max(COLLECT_FOR),
            Tier::Hold => HELD_FOR,
        }
    }
}

/// A quota that is back, predicted to run out early, or about to be lost at
/// its reset is worth nothing when it comes late. A crossed threshold can wait.
fn quota_tier(alert: &QuotaThresholdAlert) -> Tier {
    if alert.is_recovery() || alert.is_use_up() || alert.is_run_out() {
        Tier::Merge
    } else {
        Tier::Hold
    }
}

/// Whether a notice may reach a new conversation of the lead later.
pub(in crate::terminal_host::server) fn can_wait(wake: &BotWake) -> bool {
    let view = LeadView {
        is_lead: true,
        others_running: true,
        delay: LeadReportDelay::default(),
        ..Default::default()
    };
    wake.cause != BotWakeCause::Reported && view.wake_tier(wake) != Tier::Now
}

#[derive(Default)]
pub(in crate::terminal_host::server) struct PendingWakes {
    pub(in crate::terminal_host::server) wakes: Vec<BotWake>,
    pub(in crate::terminal_host::server) reminders: Vec<BotReminder>,
    pub(in crate::terminal_host::server) quota: Vec<QuotaThresholdAlert>,
    pub(in crate::terminal_host::server) view: LeadView,
}

impl PendingWakes {
    pub(in crate::terminal_host::server) fn extend(&mut self, other: Self) {
        self.wakes.extend(other.wakes);
        self.reminders.extend(other.reminders);
        self.quota.extend(other.quota);
    }

    /// When each notice has to leave, and its tier. Only the lead has tiers:
    /// other Bots are told after the collection window.
    fn timings(&self) -> impl Iterator<Item = (DateTime<Utc>, DateTime<Utc>, Tier)> + '_ {
        let view = &self.view;
        let wakes = self.wakes.iter().map(move |wake| {
            let typed = matches!(
                wake.cause,
                BotWakeCause::UserTyped
                    | BotWakeCause::TerminalAnswered
                    | BotWakeCause::UnconfirmedInput
            );
            let (tier, mut wait) = if view.is_lead {
                let tier = view.wake_tier(wake);
                (tier, view.wait(tier))
            } else {
                (Tier::Now, COLLECT_FOR)
            };
            if typed {
                wait = wait.max(TYPED_FOR);
            }
            if wake.hurried {
                wait = Duration::zero();
            }
            (wake.created_at, wake.created_at + wait, tier)
        });
        let reminders = self.reminders.iter().map(move |reminder| {
            let tier = match view.is_lead {
                true => view.reminder_tier(reminder),
                false => Tier::Now,
            };
            (
                reminder.created_at,
                reminder.created_at + view.wait(tier),
                tier,
            )
        });
        // Only the lead hears of quotas.
        let quota = self.quota.iter().map(move |alert| {
            let tier = quota_tier(alert);
            (alert.created_at, alert.created_at + view.wait(tier), tier)
        });
        wakes.chain(reminders).chain(quota)
    }

    pub(in crate::terminal_host::server) fn first_created(&self) -> Option<DateTime<Utc>> {
        self.timings().map(|(created, _, _)| created).min()
    }

    /// Everything leaves together at this time.
    pub(in crate::terminal_host::server) fn due(&self) -> Option<DateTime<Utc>> {
        self.timings().map(|(_, due, _)| due).min()
    }

    pub(in crate::terminal_host::server) fn now_due(&self) -> Option<DateTime<Utc>> {
        self.timings()
            .filter_map(|(_, due, tier)| (tier == Tier::Now).then_some(due))
            .min()
    }

    /// Whether something has waited so long that a busy moment before it is
    /// not respected any more.
    pub(in crate::terminal_host::server) fn overdue(&self, now: DateTime<Utc>) -> bool {
        self.timings()
            .any(|(_, due, tier)| tier != Tier::Now && due <= now)
    }

    /// Something that wakes the lead within minutes keeps the Host alive.
    pub(in crate::terminal_host::server) fn is_pressing(&self) -> bool {
        self.timings().any(|(_, _, tier)| tier != Tier::Hold)
    }

    /// Why a message leaves at `now`.
    pub(in crate::terminal_host::server) fn reason(&self, now: DateTime<Utc>) -> &'static str {
        let first_now = self
            .wakes
            .iter()
            .filter(|wake| self.view.wake_tier(wake) == Tier::Now)
            .filter(|wake| wake.hurried || wake.created_at + COLLECT_FOR <= now)
            .map(|wake| super::super::super::wake_summary::wake_kind(wake.cause))
            .next()
            .or_else(|| {
                self.reminders
                    .iter()
                    .filter(|reminder| self.view.reminder_tier(reminder) == Tier::Now)
                    .filter(|reminder| reminder.created_at + COLLECT_FOR <= now)
                    .map(|reminder| super::super::super::wake_summary::reminder_kind(reminder.kind))
                    .next()
            });
        if let Some(kind) = first_now {
            return kind;
        }
        let merged = self
            .timings()
            .any(|(_, due, tier)| tier == Tier::Merge && due <= now);
        if merged {
            "merged"
        } else {
            "held"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_core::runtime::BotWakeState;

    fn wake(cause: BotWakeCause, now: DateTime<Utc>) -> BotWake {
        BotWake {
            id: "w".into(),
            assignment_id: "a".into(),
            bot_id: String::new(),
            chat_id: String::new(),
            cause,
            turn_sequence: 1,
            state: BotWakeState::Queued,
            batch_id: None,
            blocked_reason: None,
            message_id: None,
            created_at: now,
            sent_at: None,
            hurried: false,
        }
    }

    fn lead(wakes: Vec<BotWake>) -> PendingWakes {
        PendingWakes {
            wakes,
            view: LeadView {
                is_lead: true,
                others_running: true,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn the_first_report_sets_the_time_and_an_urgent_notice_ends_it() {
        let now = Utc::now();
        let mut pending = lead(vec![
            wake(BotWakeCause::Reported, now),
            wake(BotWakeCause::Reported, now + Duration::minutes(4)),
        ]);
        assert_eq!(pending.due(), Some(now + Duration::minutes(5)));
        let asked = now + Duration::minutes(1);
        pending.wakes.push(wake(BotWakeCause::NeedsInput, asked));
        assert_eq!(pending.due(), Some(asked + COLLECT_FOR));
    }

    fn quota(key: &str, now: DateTime<Utc>) -> QuotaThresholdAlert {
        QuotaThresholdAlert {
            id: key.into(),
            bot_id: String::new(),
            chat_id: String::new(),
            dedupe_key: key.into(),
            body: String::new(),
            state: BotWakeState::Queued,
            blocked_reason: None,
            created_at: now,
            sent_at: None,
        }
    }

    #[test]
    fn a_quota_back_or_about_to_be_lost_leaves_after_the_merge_time() {
        let now = Utc::now();
        for key in [
            "recovered:codex:a:w:none:0",
            "useUp:codex:a:w:reset:1:first",
            "codex:a:w:reset:1:runOut",
        ] {
            let mut pending = lead(Vec::new());
            pending.quota.push(quota(key, now));
            let due = now + Duration::minutes(5);
            assert_eq!(pending.due(), Some(due), "{key}");
            assert!(pending.is_pressing(), "{key}");
            assert_eq!(pending.reason(due), "merged", "{key}");
        }
    }

    #[test]
    fn a_crossed_threshold_does_not_wake_by_itself() {
        let now = Utc::now();
        let mut pending = lead(Vec::new());
        pending.quota.push(quota("codex:a:w:none:25", now));
        assert_eq!(pending.due(), Some(now + HELD_FOR));
        assert!(!pending.is_pressing());
        assert_eq!(pending.reason(now + HELD_FOR), "held");
    }

    #[test]
    fn progress_never_wakes_by_itself_for_a_day() {
        let now = Utc::now();
        let pending = lead(vec![wake(BotWakeCause::Progress, now)]);
        assert_eq!(pending.due(), Some(now + HELD_FOR));
        assert!(!pending.is_pressing());
        assert!(can_wait(&pending.wakes[0]));
    }

    #[test]
    fn a_report_does_not_wait_without_company_a_full_list_or_a_todo() {
        let mut view = LeadView {
            is_lead: true,
            others_running: true,
            ..Default::default()
        };
        assert_eq!(view.report_tier("a"), Tier::Merge);
        view.todo_waits.insert("a".into());
        assert_eq!(view.report_tier("a"), Tier::Now);
        view.delay.todo_now = false;
        assert_eq!(view.report_tier("a"), Tier::Merge);
        view.reports_full = true;
        assert_eq!(view.report_tier("a"), Tier::Now);
        view.reports_full = false;
        view.delay.combine_reports = false;
        assert_eq!(view.report_tier("a"), Tier::Now);
        view.delay.combine_reports = true;
        view.others_running = false;
        assert_eq!(view.report_tier("a"), Tier::Now);
    }
}
