//! Bots and their schedules. The Host is the only writer, so every app and
//! paired phone sees the same list; a revision guards concurrent edits.
use super::{
    bot_assignment_store::forget_bots, next_occurrence, validate_schedule, AutomationSchedule,
    RuntimeStore,
};
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::SqliteConnection;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use uuid::Uuid;

const KEY: &str = "management.bots.v1";
/// Two apps kept up to 100 each before the Host owned the list.
pub const MAX_MANAGEMENT_BOTS: usize = 200;
const MAX_SCHEDULES: usize = 200;
const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_PROMPT: usize = 8000;
/// Largest countdown duration allowed for a one-time timer (30 days).
pub const MAX_COUNTDOWN_SECONDS: u64 = 30 * 24 * 3600;
pub const BOTS_REVISION_CONFLICT: &str = "management_bots_revision_conflict";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagementBotWorktree {
    pub project_id: String,
    pub workspace_id: String,
    pub host_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagementBot {
    pub id: String,
    pub name: String,
    pub purpose: String,
    pub archived: bool,
    pub session_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home_session_id: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub worktrees_by_session: BTreeMap<String, ManagementBotWorktree>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// Model and thinking level chosen for every new chat of this Bot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    /// Chats created for this Bot. Earlier versions also linked others.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub own_session_ids: Vec<String>,
    /// Unknown for a Bot saved while its purpose was only a local note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shares_purpose: Option<bool>,
}

/// What a Bot can be called, in the units of the apps.
pub const MAX_BOT_NAME: usize = 80;

impl ManagementBot {
    /// The main chat: the one chosen, or else the first one.
    pub fn home(&self) -> Option<&str> {
        let chosen = self.home_session_id.as_ref();
        chosen
            .filter(|id| self.session_ids.contains(id))
            .or(self.session_ids.first())
            .map(String::as_str)
    }

    /// The purpose as its Agent may read it.
    pub fn shared_purpose(&self) -> &str {
        if self.shares_purpose == Some(true) {
            &self.purpose
        } else {
            ""
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BotScheduleResult {
    Running,
    NeedsYou,
    Done,
    Failed,
    /// The Host was not running at the time and it was too late to catch up.
    Missed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagementBotSchedule {
    pub id: String,
    pub bot_id: String,
    pub name: String,
    pub prompt: String,
    pub schedule: AutomationSchedule,
    pub enabled: bool,
    /// Every run continues in this chat, so runs know about earlier ones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_run_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_run_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_result: Option<BotScheduleResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    /// When true, due runs enter the Bot's group-chat reminder queue instead of
    /// opening a standalone schedule chat.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deliver_to_group_chat: bool,
    /// Optional countdown duration in seconds used when created as a countdown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub countdown_seconds: Option<u64>,
}

impl ManagementBotSchedule {
    /// Moves to the first run after `now`. A schedule without one is finished.
    pub fn plan(&mut self, now: DateTime<Utc>) -> Result<()> {
        self.next_run_at = next_occurrence(&self.id, &self.schedule, now)
            .map_err(anyhow::Error::msg)?
            .map(|run| run.scheduled_at);
        if self.next_run_at.is_none() {
            self.enabled = false;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagementBots {
    pub revision: u64,
    /// Files of earlier app versions that were taken over, each exactly once.
    #[serde(default)]
    pub imported: BTreeSet<String>,
    pub bots: Vec<ManagementBot>,
    #[serde(default)]
    pub schedules: Vec<ManagementBotSchedule>,
}

fn canonical(id: &str) -> bool {
    Uuid::parse_str(id).is_ok_and(|uuid| uuid.to_string() == id)
}

fn text(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.encode_utf16().count() <= max
}

impl ManagementBots {
    pub fn bot(&self, id: &str) -> Option<&ManagementBot> {
        self.bots.iter().find(|bot| bot.id == id)
    }

    /// The Bot a conversation belongs to.
    pub fn owner(&self, chat: &str) -> Option<&ManagementBot> {
        let mut bots = self.bots.iter();
        bots.find(|bot| bot.session_ids.iter().any(|id| id == chat))
    }

    /// Reserves a conversation for a Bot.
    pub fn link(&mut self, bot: &str, session: &str) -> Result<()> {
        if self
            .bots
            .iter()
            .any(|bot| bot.session_ids.iter().any(|id| id == session))
        {
            bail!("The conversation already belongs to a Bot");
        }
        let bot = self
            .bots
            .iter_mut()
            .find(|item| item.id == bot && !item.archived)
            .context("Bot not found")?;
        bot.session_ids.push(session.to_owned());
        bot.own_session_ids.push(session.to_owned());
        Ok(())
    }

    /// Takes over a list saved by an app. Both apps could hold a copy of one
    /// Bot; the copy that arrived first keeps its text and gains the chats.
    pub fn import(&mut self, source: &str, bots: Vec<ManagementBot>) {
        if !self.imported.insert(source.to_owned()) {
            return;
        }
        let mut used: HashSet<String> = self
            .bots
            .iter()
            .flat_map(|bot| bot.session_ids.iter().cloned())
            .collect();
        for mut bot in bots {
            bot.session_ids.retain(|id| used.insert(id.clone()));
            let ids = &bot.session_ids;
            bot.own_session_ids.retain(|id| ids.contains(id));
            bot.worktrees_by_session.retain(|id, _| ids.contains(id));
            bot.home_session_id = bot.home_session_id.filter(|id| ids.contains(id));
            if let Some(known) = self.bots.iter_mut().find(|known| known.id == bot.id) {
                known.session_ids.extend(bot.session_ids);
                known.own_session_ids.extend(bot.own_session_ids);
                known.worktrees_by_session.extend(bot.worktrees_by_session);
                known.home_session_id = known.home_session_id.take().or(bot.home_session_id);
            } else {
                self.bots.push(bot);
            }
        }
    }

    fn validate(&self) -> Result<()> {
        let mut ids = HashSet::new();
        let mut sessions = HashSet::new();
        let key = |value: &str| text(value, 256);
        let bots = self.bots.len() <= MAX_MANAGEMENT_BOTS
            && self.bots.iter().all(|bot| {
                canonical(&bot.id)
                    && ids.insert(bot.id.as_str())
                    && text(&bot.name, MAX_BOT_NAME)
                    && !bot.name.chars().any(char::is_control)
                    && bot.purpose.encode_utf16().count() <= 500
                    && bot
                        .session_ids
                        .iter()
                        .all(|id| canonical(id) && sessions.insert(id.as_str()))
                    && bot
                        .own_session_ids
                        .iter()
                        .chain(&bot.home_session_id)
                        .chain(bot.worktrees_by_session.keys())
                        .all(|id| bot.session_ids.contains(id))
                    && bot.avatar.as_deref().is_none_or(key)
                    && bot.provider.as_deref().is_none_or(key)
                    && bot.model.as_deref().is_none_or(key)
                    && bot.effort.as_deref().is_none_or(key)
                    && bot.worktrees_by_session.values().all(|target| {
                        key(&target.project_id)
                            && key(&target.workspace_id)
                            && key(&target.host_id)
                            && target.instance_id.as_deref().is_none_or(key)
                    })
            });
        if !bots {
            bail!("Invalid Bots");
        }
        let mut ids = HashSet::new();
        for item in &self.schedules {
            if !canonical(&item.id)
                || !ids.insert(item.id.as_str())
                || self.bot(&item.bot_id).is_none()
                || !text(&item.name, 80)
                || item.name.chars().any(char::is_control)
                || !text(&item.prompt, MAX_PROMPT)
            {
                bail!("Invalid Bot schedule");
            }
            validate_schedule(&item.schedule).map_err(anyhow::Error::msg)?;
            if item
                .countdown_seconds
                .is_some_and(|seconds| !(1..=MAX_COUNTDOWN_SECONDS).contains(&seconds))
            {
                bail!("Invalid Bot schedule countdown");
            }
        }
        if self.schedules.len() > MAX_SCHEDULES {
            bail!("Too many Bot schedules");
        }
        Ok(())
    }
}

pub(super) async fn bots_in(connection: &mut SqliteConnection) -> Result<ManagementBots> {
    let raw: Option<String> = sqlx::query_scalar("SELECT value FROM runtimeMetadata WHERE key = ?")
        .bind(KEY)
        .fetch_optional(connection)
        .await?;
    raw.map_or_else(
        || Ok(ManagementBots::default()),
        |raw| serde_json::from_str(&raw).context("Invalid stored Bots"),
    )
}

/// What the chat of a Bot in the group chat is called by default.
pub fn group_chat_title(bot: &str) -> String {
    format!("{bot} in Group Chat")
}

/// The main chat has the name and the pin of its Bot. An app that still knows
/// the old ones cannot bring them back, because the revision of the chat
/// changes too.
async fn follow_bots(
    connection: &mut SqliteConnection,
    before: &ManagementBots,
    after: &ManagementBots,
) -> Result<()> {
    for bot in &after.bots {
        let Some(old) = before.bot(&bot.id) else {
            continue;
        };
        if (&old.name, old.pinned) == (&bot.name, bot.pinned) {
            continue;
        }
        for chat in &bot.session_ids {
            if bot.home() == Some(chat) {
                sqlx::query("UPDATE managementSessions SET title=?1,pinned=?2,revision=revision+1 WHERE id=?3 AND (title<>?1 OR pinned<>?2)")
                    .bind(&bot.name).bind(bot.pinned).bind(chat)
                    .execute(&mut *connection).await?;
            } else if old.name != bot.name {
                sqlx::query("UPDATE managementSessions SET title=?,revision=revision+1 WHERE id=? AND title=?")
                    .bind(group_chat_title(&bot.name)).bind(chat).bind(group_chat_title(&old.name))
                    .execute(&mut *connection).await?;
            }
        }
    }
    Ok(())
}

/// Checks and writes a changed list, in the transaction that read `current`.
/// None when nothing changed.
pub(super) async fn save_bots(
    connection: &mut SqliteConnection,
    current: &ManagementBots,
    mut next: ManagementBots,
) -> Result<Option<ManagementBots>> {
    let kept: HashSet<String> = next.bots.iter().map(|bot| bot.id.clone()).collect();
    next.schedules.retain(|item| kept.contains(&item.bot_id));
    if next == *current {
        return Ok(None);
    }
    next.validate()?;
    let lead: Option<String> = sqlx::query_scalar("SELECT leadBotId FROM roomState")
        .fetch_optional(&mut *connection)
        .await?
        .flatten();
    if let Some(lead) = lead.and_then(|id| current.bot(&id)) {
        let stays = next
            .bot(&lead.id)
            .is_some_and(|bot| lead.archived || !bot.archived);
        if !stays {
            bail!("The lead of the group chat stays. It cannot be archived or deleted.");
        }
    }
    if next.bots != current.bots {
        next.revision = current.revision + 1;
    }
    let raw = serde_json::to_string(&next)?;
    if raw.len() > MAX_BYTES {
        bail!("Too many Bots");
    }
    let removed = current.bots.iter().map(|bot| bot.id.as_str());
    let removed: Vec<&str> = removed.filter(|id| !kept.contains(*id)).collect();
    forget_bots(connection, removed).await?;
    sqlx::query("INSERT INTO runtimeMetadata (key,value,updatedAt) VALUES (?,?,strftime('%Y-%m-%dT%H:%M:%fZ','now')) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updatedAt=excluded.updatedAt")
        .bind(KEY).bind(raw).execute(&mut *connection).await?;
    follow_bots(connection, current, &next).await?;
    Ok(Some(next))
}

impl RuntimeStore {
    pub async fn management_bots(&self) -> Result<ManagementBots> {
        self.get_metadata(KEY).await?.map_or_else(
            || Ok(ManagementBots::default()),
            |raw| serde_json::from_str(&raw).context("Invalid stored Bots"),
        )
    }

    /// Applies one change atomically. `expected` is the revision an editor
    /// saw; the Host itself passes none for changes that cannot conflict.
    /// Unchanged Bots keep their revision, which run results rely on.
    pub async fn edit_management_bots(
        &self,
        expected: Option<u64>,
        edit: impl FnOnce(&mut ManagementBots) -> Result<()> + Send,
    ) -> Result<ManagementBots> {
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let current = bots_in(&mut tx).await?;
        if expected.is_some_and(|revision| revision != current.revision) {
            bail!(BOTS_REVISION_CONFLICT);
        }
        let mut next = current.clone();
        edit(&mut next)?;
        let Some(next) = save_bots(&mut tx, &current, next).await? else {
            return Ok(current);
        };
        tx.commit().await?;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u32) -> String {
        format!("{n:08}-0000-4000-8000-000000000001")
    }
    fn bot(n: u32, name: &str, sessions: &[u32]) -> ManagementBot {
        let sessions: Vec<String> = sessions.iter().map(|n| id(*n)).collect();
        ManagementBot {
            id: id(n),
            name: name.into(),
            session_ids: sessions.clone(),
            own_session_ids: sessions,
            ..Default::default()
        }
    }
    fn daily(bot: u32) -> ManagementBotSchedule {
        ManagementBotSchedule {
            id: id(900 + bot),
            bot_id: id(bot),
            name: "Morning".into(),
            prompt: "Check CI".into(),
            schedule: AutomationSchedule::Recurring {
                cron: "0 9 * * *".into(),
                timezone: "Asia/Taipei".into(),
                start_at: None,
                end_at: None,
                max_scheduled_runs: None,
            },
            enabled: true,
            session_id: None,
            next_run_at: None,
            last_run_at: None,
            last_result: None,
            last_error: None,
            deliver_to_group_chat: false,
            countdown_seconds: None,
        }
    }

    #[tokio::test]
    async fn stale_edits_are_refused_and_deleting_a_bot_removes_its_schedules() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let saved = store
            .edit_management_bots(Some(0), |all| {
                all.bots = vec![bot(1, "Scout", &[11]), bot(2, "Second", &[])];
                all.schedules = vec![daily(1), daily(2)];
                Ok(())
            })
            .await
            .unwrap();
        assert_eq!(saved.revision, 1);
        let stale = store.edit_management_bots(Some(0), |all| {
            all.bots.clear();
            Ok(())
        });
        assert_eq!(stale.await.unwrap_err().to_string(), BOTS_REVISION_CONFLICT);
        // A run result never makes an open editor stale.
        let ran = store
            .edit_management_bots(None, |all| {
                all.schedules[0].last_result = Some(BotScheduleResult::Done);
                Ok(())
            })
            .await
            .unwrap();
        assert_eq!(ran.revision, 1);
        let left = store
            .edit_management_bots(Some(1), |all| {
                all.bots.retain(|bot| bot.id != id(1));
                Ok(())
            })
            .await
            .unwrap();
        assert_eq!(left.schedules, vec![daily(2)]);
        assert_eq!(store.management_bots().await.unwrap(), left);
        let shared = store.edit_management_bots(None, |all| {
            all.bots = vec![bot(1, "A", &[11]), bot(2, "B", &[11])];
            Ok(())
        });
        assert!(shared.await.is_err());
    }

    #[test]
    fn each_file_is_taken_over_once_and_no_chat_is_shared() {
        let mut all = ManagementBots::default();
        all.import("classic", vec![bot(1, "Scout", &[11])]);
        all.import(
            "gpui",
            vec![bot(1, "Old name", &[11, 12]), bot(2, "Other", &[12, 13])],
        );
        all.import("classic", vec![bot(3, "Again", &[14])]);
        assert_eq!(all.bots.len(), 2);
        assert_eq!(all.bots[0].name, "Scout");
        assert_eq!(all.bots[0].session_ids, [id(11), id(12)]);
        assert_eq!(all.bots[1].own_session_ids, [id(13)]);
        all.validate().unwrap();
        all.link(&id(2), &id(20)).unwrap();
        assert!(all.link(&id(1), &id(20)).is_err());
    }

    #[test]
    fn a_schedule_plans_ahead_and_a_single_run_finishes() {
        let now: DateTime<Utc> = "2026-12-24T00:00:00Z".parse().unwrap();
        let mut item = daily(1);
        item.plan(now).unwrap();
        assert_eq!(
            item.next_run_at,
            Some("2026-12-24T01:00:00Z".parse().unwrap())
        );
        item.schedule = AutomationSchedule::OneTime {
            at: now,
            timezone: "UTC".into(),
        };
        item.plan(now).unwrap();
        assert!(!item.enabled && item.next_run_at.is_none());
    }
}
