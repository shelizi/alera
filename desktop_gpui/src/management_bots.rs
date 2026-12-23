//! Local Bot groupings. The Runtime Host remains the sole session owner.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;

const MAX_BYTES: usize = 262_144;
const MAX_BOTS: usize = 100;
const GPUI_FILE: &str = "management-bots-gpui-v1.json";
const CLASSIC_FILE: &str = "management-bots-v1.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotWorktree {
    pub project_id: String,
    pub workspace_id: String,
    pub host_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotProfile {
    pub id: String,
    pub name: String,
    pub purpose: String,
    pub archived: bool,
    pub session_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home_session_id: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub worktrees_by_session: BTreeMap<String, BotWorktree>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    /// Agent for new chats. Existing chats keep theirs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    /// The conversations created for this Bot. Earlier versions also linked
    /// existing ones without saying so, and those are never archived with it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub own_session_ids: Vec<String>,
    /// Whether the Agent may read the purpose. Unknown for a Bot saved while
    /// it was still promised to be a local note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shares_purpose: Option<bool>,
}

#[derive(Clone)]
pub struct BotStore {
    directory: PathBuf,
}

#[derive(Serialize, Deserialize)]
struct Document {
    version: u32,
    bots: Vec<BotProfile>,
}

#[derive(Clone)]
pub enum BotEdit {
    Upsert {
        id: Option<String>,
        name: String,
        purpose: String,
        avatar: Option<String>,
        provider: Option<String>,
    },
    Pin(String, bool),
    SharePurpose(String, bool),
    /// Swaps places with the neighbor that is shown above or below.
    Move {
        id: String,
        up: bool,
    },
    Delete(String),
    Archive(String),
    Unarchive(String),
    /// Adds a conversation reserved for this Bot.
    Link {
        bot: String,
        session: String,
    },
    Unlink {
        bot: String,
        session: String,
    },
    SetHome {
        bot: String,
        session: Option<String>,
    },
    SetWorktree {
        bot: String,
        session: String,
        target: Option<BotWorktree>,
    },
    ImportClassic,
}

pub fn valid_session_id(id: &str) -> bool {
    Uuid::parse_str(id).is_ok_and(|uuid| uuid.to_string() == id)
}

fn invalid() -> io::Error {
    io::Error::new(ErrorKind::InvalidData, "Invalid local Bot metadata")
}

fn validate(profiles: &[BotProfile]) -> io::Result<()> {
    let mut ids = HashSet::new();
    let mut sessions = HashSet::new();
    let valid_key = |value: &str| !value.is_empty() && value.encode_utf16().count() <= 256;
    if profiles.len() > MAX_BOTS {
        return Err(invalid());
    }
    for profile in profiles {
        if !valid_session_id(&profile.id)
            || !ids.insert(&profile.id)
            || profile.name.trim().is_empty()
            || profile.name.encode_utf16().count() > 80
            || profile.purpose.encode_utf16().count() > 500
            || !profile
                .session_ids
                .iter()
                .all(|id| valid_session_id(id) && sessions.insert(id))
            || !profile.avatar.as_deref().is_none_or(valid_key)
            || !profile.provider.as_deref().is_none_or(valid_key)
            || profile
                .home_session_id
                .as_ref()
                .is_some_and(|id| !profile.session_ids.contains(id))
            || !profile
                .worktrees_by_session
                .iter()
                .all(|(session, target)| {
                    profile.session_ids.contains(session)
                        && valid_key(&target.project_id)
                        && valid_key(&target.workspace_id)
                        && valid_key(&target.host_id)
                        && target.instance_id.as_deref().is_none_or(valid_key)
                })
        {
            return Err(invalid());
        }
    }
    Ok(())
}

fn read(path: &Path) -> io::Result<Vec<BotProfile>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut data = Vec::new();
    file.take((MAX_BYTES + 1) as u64).read_to_end(&mut data)?;
    if data.len() > MAX_BYTES {
        return Err(invalid());
    }
    let document: Document = serde_json::from_slice(&data).map_err(|_| invalid())?;
    if document.version != 1 {
        return Err(invalid());
    }
    validate(&document.bots)?;
    Ok(document.bots)
}

impl BotStore {
    pub fn new(directory: PathBuf) -> Self {
        Self { directory }
    }

    pub fn load(&self) -> io::Result<Vec<BotProfile>> {
        read(&self.directory.join(GPUI_FILE))
    }

    pub fn classic_available(&self) -> bool {
        self.directory.join(CLASSIC_FILE).is_file()
    }

    pub fn apply(&self, edit: BotEdit) -> io::Result<Vec<BotProfile>> {
        fs::create_dir_all(&self.directory)?;
        // GPUI windows/processes can edit in parallel. Classic has no
        // common lock, so import a snapshot instead of sharing its writer.
        let serialized_edit = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.directory.join("management-bots-gpui.lock"))?;
        serialized_edit.lock()?;
        let mut bots = self.load()?;
        let find = |bots: &[BotProfile], id: &str| {
            bots.iter()
                .position(|candidate| candidate.id == id && !candidate.archived)
                .ok_or_else(invalid)
        };
        match edit {
            BotEdit::Upsert {
                id,
                name,
                purpose,
                avatar,
                provider,
            } => {
                let name = name.trim().to_owned();
                let purpose = purpose.trim().to_owned();
                if let Some(id) = id {
                    let index = find(&bots, &id)?;
                    bots[index].name = name;
                    bots[index].purpose = purpose;
                    bots[index].avatar = avatar;
                    bots[index].provider = provider;
                    bots[index].shares_purpose = Some(true);
                } else {
                    bots.push(BotProfile {
                        id: Uuid::new_v4().to_string(),
                        name,
                        purpose,
                        avatar,
                        provider,
                        shares_purpose: Some(true),
                        ..Default::default()
                    });
                }
            }
            BotEdit::Pin(id, pinned) => {
                let index = find(&bots, &id)?;
                bots[index].pinned = pinned;
            }
            BotEdit::SharePurpose(id, shares) => {
                let index = find(&bots, &id)?;
                bots[index].shares_purpose = Some(shares);
            }
            BotEdit::Move { id, up } => {
                let index = find(&bots, &id)?;
                let shown = |bot: &BotProfile| !bot.archived && bot.pinned == bots[index].pinned;
                let neighbor = if up {
                    bots[..index].iter().rposition(shown)
                } else {
                    bots[index + 1..]
                        .iter()
                        .position(shown)
                        .map(|offset| index + 1 + offset)
                };
                if let Some(neighbor) = neighbor {
                    bots.swap(index, neighbor);
                }
            }
            BotEdit::Delete(id) => {
                if !bots.iter().any(|bot| bot.id == id) {
                    return Err(invalid());
                }
                bots.retain(|bot| bot.id != id);
            }
            BotEdit::Archive(id) => {
                let index = find(&bots, &id)?;
                bots[index].archived = true;
            }
            BotEdit::Unarchive(id) => {
                let index = bots
                    .iter()
                    .position(|candidate| candidate.id == id && candidate.archived)
                    .ok_or_else(invalid)?;
                bots[index].archived = false;
            }
            BotEdit::Link { bot, session } => {
                let index = find(&bots, &bot)?;
                if !valid_session_id(&session)
                    || bots.iter().any(|item| item.session_ids.contains(&session))
                {
                    return Err(invalid());
                }
                bots[index].session_ids.push(session.clone());
                bots[index].own_session_ids.push(session);
            }
            BotEdit::Unlink { bot, session } => {
                let index = find(&bots, &bot)?;
                bots[index].session_ids.retain(|id| id != &session);
                bots[index].own_session_ids.retain(|id| id != &session);
                if bots[index].home_session_id.as_ref() == Some(&session) {
                    bots[index].home_session_id = None;
                }
                bots[index].worktrees_by_session.remove(&session);
            }
            BotEdit::SetHome { bot, session } => {
                let index = find(&bots, &bot)?;
                if session
                    .as_ref()
                    .is_some_and(|id| !bots[index].session_ids.contains(id))
                {
                    return Err(invalid());
                }
                bots[index].home_session_id = session;
            }
            BotEdit::SetWorktree {
                bot,
                session,
                target,
            } => {
                let index = find(&bots, &bot)?;
                let profile = &mut bots[index];
                if !profile.session_ids.contains(&session) {
                    return Err(invalid());
                }
                if let Some(target) = target {
                    profile.worktrees_by_session.insert(session, target);
                } else {
                    profile.worktrees_by_session.remove(&session);
                }
            }
            BotEdit::ImportClassic => {
                if !bots.is_empty() || !self.classic_available() {
                    return Err(invalid());
                }
                bots = read(&self.directory.join(CLASSIC_FILE))?;
                // Classic keeps using these, so they are not this copy's to archive.
                for bot in &mut bots {
                    bot.own_session_ids.clear();
                }
            }
        }
        validate(&bots)?;
        let mut temporary = tempfile::NamedTempFile::new_in(&self.directory)?;
        let document = Document { version: 1, bots };
        let data = serde_json::to_vec(&document).map_err(|_| invalid())?;
        if data.len() > MAX_BYTES {
            return Err(invalid());
        }
        temporary.write_all(&data)?;
        temporary.as_file().sync_all()?;
        temporary
            .persist(self.directory.join(GPUI_FILE))
            .map_err(|error| error.error)?;
        Ok(document.bots)
    }
}

/// A Host conversation as the Bots section shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BotSession {
    pub id: String,
    pub title: String,
    pub revision: u64,
    pub pinned: bool,
    pub archived: bool,
    pub working: bool,
    pub waiting: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum BotPresence {
    NeedsYou,
    Working,
    #[default]
    Idle,
}

impl BotProfile {
    /// Home is the conversation the user chose, or else the first one.
    pub fn home(&self) -> Option<&str> {
        self.home_session_id
            .as_ref()
            .filter(|id| self.session_ids.contains(id))
            .or(self.session_ids.first())
            .map(String::as_str)
    }

    pub fn needs_purpose_choice(&self) -> bool {
        self.shares_purpose.is_none() && !self.purpose.trim().is_empty()
    }

    pub fn shared_purpose(&self) -> &str {
        if self.shares_purpose == Some(true) {
            &self.purpose
        } else {
            ""
        }
    }

    pub fn presence(&self, sessions: &[BotSession]) -> BotPresence {
        let mut own = sessions
            .iter()
            .filter(|row| !row.archived && self.session_ids.contains(&row.id));
        if own.clone().any(|row| row.waiting) {
            BotPresence::NeedsYou
        } else if own.any(|row| row.working) {
            BotPresence::Working
        } else {
            BotPresence::Idle
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BotSort {
    #[default]
    Manual,
    Attention,
    Name,
}

/// Pinned Bots always come first. The rest of the order is the chosen one.
pub fn list_bots<'a>(
    bots: &'a [BotProfile],
    sessions: &[BotSession],
    sort: BotSort,
    query: &str,
    archived: bool,
) -> Vec<&'a BotProfile> {
    let query = query.trim().to_lowercase();
    let mut shown: Vec<_> = bots
        .iter()
        .filter(|bot| archived || !bot.archived)
        .filter(|bot| {
            query.is_empty()
                || bot.name.to_lowercase().contains(&query)
                || bot.purpose.to_lowercase().contains(&query)
                || sessions.iter().any(|row| {
                    bot.session_ids.contains(&row.id) && row.title.to_lowercase().contains(&query)
                })
        })
        .collect();
    match sort {
        BotSort::Manual => {}
        BotSort::Attention => shown.sort_by_key(|bot| bot.presence(sessions)),
        BotSort::Name => shown.sort_by_key(|bot| bot.name.to_lowercase()),
    }
    shown.sort_by_key(|bot| (bot.archived, !bot.pinned));
    shown
}

pub fn bot_chats(value: &serde_json::Value) -> io::Result<Vec<BotSession>> {
    let items = value["items"].as_array().ok_or_else(invalid)?;
    let mut seen = HashSet::new();
    let mut sessions = Vec::with_capacity(items.len());
    for item in items {
        let (record, live) = (&item["record"], &item["live"]);
        let id = record["id"]
            .as_str()
            .filter(|id| valid_session_id(id))
            .ok_or_else(invalid)?;
        let title = record["title"].as_str().ok_or_else(invalid)?;
        if !seen.insert(id) {
            return Err(invalid());
        }
        sessions.push(BotSession {
            id: id.to_owned(),
            title: title.to_owned(),
            revision: record["revision"].as_u64().unwrap_or_default(),
            pinned: record["pinned"] == true,
            archived: record["archived"] == true,
            working: matches!(
                live["phase"].as_str(),
                Some("starting" | "queued" | "running" | "cancelling")
            ),
            waiting: live["pendingApprovals"].as_u64().unwrap_or_default() > 0,
        });
    }
    Ok(sessions)
}

/// The registered paths are consumed only after joining all four Host
/// identity fields. Never select by title, branch, project alone, or fallback.
pub fn exact_bot_workspace<'a>(
    catalog: &'a crate::runtime_catalog::RuntimeCatalog,
    target: &BotWorktree,
) -> Option<&'a crate::runtime_catalog::RuntimeWorkspace> {
    if target.instance_id.is_none()
        || catalog
            .workspace_navigation_identity
            .get(&target.workspace_id)
            != Some(target)
    {
        return None;
    }
    let mut eligible = catalog.workspaces.iter().filter(|workspace| {
        workspace.id == target.workspace_id
            && workspace.project_id == target.project_id
            && !workspace.is_archived
    });
    let exact = eligible.next()?;
    (eligible.next().is_none()
        && catalog
            .workspaces
            .iter()
            .filter(|row| row.path == exact.path)
            .count()
            == 1)
        .then_some(exact)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new(name: &str) -> BotEdit {
        BotEdit::Upsert {
            id: None,
            name: name.into(),
            purpose: "Local notes".into(),
            avatar: Some("bug".into()),
            provider: Some("codex".into()),
        }
    }

    #[test]
    fn profiles_reopen_and_session_identity_is_unique() {
        let temp = tempfile::tempdir().unwrap();
        let store = BotStore::new(temp.path().into());
        store.apply(new("First")).unwrap();
        let profiles = store.apply(new("Second")).unwrap();
        let first = profiles[0].id.clone();
        let second = profiles[1].id.clone();
        let session = Uuid::new_v4().to_string();
        store
            .apply(BotEdit::Link {
                bot: first.clone(),
                session: session.clone(),
            })
            .unwrap();
        assert!(store
            .apply(BotEdit::Link {
                bot: second,
                session: session.clone()
            })
            .is_err());
        let target = BotWorktree {
            project_id: "project".into(),
            workspace_id: "workspace".into(),
            host_id: "local".into(),
            instance_id: Some("instance".into()),
        };
        store
            .apply(BotEdit::SetWorktree {
                bot: first.clone(),
                session: session.clone(),
                target: Some(target.clone()),
            })
            .unwrap();
        let reopened = BotStore::new(temp.path().into());
        assert_eq!(
            reopened.load().unwrap()[0].worktrees_by_session[&session],
            target
        );
        let unlinked = reopened
            .apply(BotEdit::Unlink {
                bot: first.clone(),
                session,
            })
            .unwrap();
        assert!(unlinked[0].session_ids.is_empty() && unlinked[0].worktrees_by_session.is_empty());
        assert!(reopened.apply(BotEdit::Archive(first)).unwrap()[0].archived);
    }

    #[test]
    fn classic_snapshot_is_compatible_and_never_overwritten() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join(CLASSIC_FILE);
        let input = br#"{"version":1,"bots":[{"id":"10000000-0000-0000-0000-000000000001","name":"Classic","purpose":"","archived":false,"sessionIds":["20000000-0000-0000-0000-000000000002"],"worktreesBySession":{"20000000-0000-0000-0000-000000000002":{"projectId":"p","workspaceId":"w","hostId":"local","instanceId":"v1"}}}]}"#;
        fs::write(&file, input).unwrap();
        let store = BotStore::new(temp.path().into());
        assert!(store.load().unwrap().is_empty());
        let imported = store.apply(BotEdit::ImportClassic).unwrap();
        assert_eq!(imported[0].name, "Classic");
        assert_eq!(store.load().unwrap(), imported);
        assert!(store.apply(BotEdit::ImportClassic).is_err());
        store.apply(new("GPUI")).unwrap();
        assert_eq!(fs::read(file).unwrap(), input);
    }

    #[test]
    fn verified_links_use_ids_even_when_labels_match() {
        let a = Uuid::new_v4().to_string();
        let b = Uuid::new_v4().to_string();
        let c = Uuid::new_v4().to_string();
        let item = |id: &str, archived: bool| {
            serde_json::json!({
                "record":{"id":id,"title":"Same Display Name","archived":archived}
            })
        };
        let sessions = bot_chats(&serde_json::json!({"items":[
            item(&a, false), item(&b, false), item(&c, true)
        ]}))
        .unwrap();
        assert_eq!(
            sessions
                .iter()
                .map(|s| (s.id.as_str(), s.archived))
                .collect::<Vec<_>>(),
            [(a.as_str(), false), (b.as_str(), false), (c.as_str(), true)]
        );
        assert!(bot_chats(
            &serde_json::json!({"items":[item(&a, false), item(&a, false)]})
        )
        .is_err());
    }

    #[test]
    fn worktree_navigation_refuses_replacement_archive_and_ambiguous_path() {
        use crate::runtime_catalog::parse_runtime_catalog;
        use serde_json::json;
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().to_string_lossy();
        let projects = json!({"kind":"projects","items":[{"id":"p","name":"Same Display Name","repoPath":root}]});
        let workspace = |id: &str, instance: &str, archived: bool| {
            let mut row = json!({"id":id,"projectId":"p","name":"Same Display Name","path":root,
                "hostId":"local","status":"active","instanceId":instance});
            if archived {
                row["archivedAt"] = json!("2026-12-21");
            }
            row
        };
        let catalog = |items| {
            parse_runtime_catalog(&projects, &json!({"kind":"workspaces","items":items})).unwrap()
        };
        let saved = BotWorktree {
            project_id: "p".into(),
            workspace_id: "w".into(),
            host_id: "local".into(),
            instance_id: Some("original".into()),
        };
        assert!(
            exact_bot_workspace(&catalog(vec![workspace("w", "original", false)]), &saved)
                .is_some()
        );
        for items in [
            vec![],
            vec![workspace("w", "replacement", false)],
            vec![workspace("w", "original", true)],
            vec![
                workspace("w", "original", false),
                workspace("w", "another", false),
            ],
            vec![
                workspace("w", "original", false),
                workspace("other", "another", false),
            ],
        ] {
            assert!(exact_bot_workspace(&catalog(items), &saved).is_none());
        }
    }

    #[test]
    fn explicit_home_survives_reload_and_never_uses_a_neighbor() {
        let directory = tempfile::tempdir().unwrap();
        let store = BotStore::new(directory.path().to_owned());
        let bot = store.apply(new("Bot")).unwrap()[0].id.clone();
        let first = Uuid::new_v4().to_string();
        let second = Uuid::new_v4().to_string();
        store
            .apply(BotEdit::Link {
                bot: bot.clone(),
                session: first.clone(),
            })
            .unwrap();
        assert!(store
            .apply(BotEdit::SetHome {
                bot: bot.clone(),
                session: Some(second.clone())
            })
            .is_err());
        store
            .apply(BotEdit::Link {
                bot: bot.clone(),
                session: second.clone(),
            })
            .unwrap();
        store
            .apply(BotEdit::SetHome {
                bot: bot.clone(),
                session: Some(second.clone()),
            })
            .unwrap();
        let profile = store.load().unwrap().pop().unwrap();
        assert_eq!(profile.home(), Some(second.as_str()));
        let unlinked = store
            .apply(BotEdit::Unlink {
                bot,
                session: second,
            })
            .unwrap();
        assert!(unlinked[0].home_session_id.is_none());
        assert_eq!(unlinked[0].home(), Some(first.as_str()));
    }

    #[test]
    fn concurrent_writers_reload_under_the_same_lock() {
        let temp = tempfile::tempdir().unwrap();
        let store = BotStore::new(temp.path().into());
        std::thread::scope(|scope| {
            let first = scope.spawn(|| store.apply(new("First")).unwrap());
            let second = scope.spawn(|| store.apply(new("Second")).unwrap());
            first.join().unwrap();
            second.join().unwrap();
        });
        let mut names = store
            .load()
            .unwrap()
            .into_iter()
            .map(|bot| bot.name)
            .collect::<Vec<_>>();
        names.sort();
        assert_eq!(names, ["First", "Second"]);
    }

    #[test]
    fn invalid_or_oversized_database_is_not_clobbered() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(GPUI_FILE);
        let store = BotStore::new(temp.path().into());
        for bytes in [
            br#"{"version":2,"bots":[]}"#.to_vec(),
            vec![b' '; MAX_BYTES + 1],
        ] {
            fs::write(&path, &bytes).unwrap();
            assert!(store.apply(new("Must not overwrite")).is_err());
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
    }

    #[test]
    fn archived_bot_can_be_restored_and_its_session_unlinked() {
        let directory = tempfile::tempdir().unwrap();
        let store = BotStore::new(directory.path().to_owned());
        let first = store.apply(new("First")).unwrap()[0].id.clone();
        let second = store.apply(new("Second")).unwrap()[1].id.clone();
        let session = Uuid::new_v4().to_string();
        store
            .apply(BotEdit::Link {
                bot: first.clone(),
                session: session.clone(),
            })
            .unwrap();
        let archived = store.apply(BotEdit::Archive(first.clone())).unwrap();
        assert!(archived[0].archived);
        // Archiving an already archived bot or unarchiving an active bot fails.
        assert!(store.apply(BotEdit::Archive(first.clone())).is_err());
        assert!(store.apply(BotEdit::Unarchive(second.clone())).is_err());
        // Restoring makes the bot editable again so the session can be moved.
        let restored = store.apply(BotEdit::Unarchive(first.clone())).unwrap();
        assert!(!restored[0].archived);
        assert_eq!(restored[0].session_ids, &[session.clone()]);
        store
            .apply(BotEdit::Unlink {
                bot: first,
                session: session.clone(),
            })
            .unwrap();
        let moved = store
            .apply(BotEdit::Link {
                bot: second,
                session: session.clone(),
            })
            .unwrap();
        assert_eq!(moved[1].session_ids, &[session]);
    }

    #[test]
    fn order_pins_search_and_deletion_keep_every_other_bot() {
        let directory = tempfile::tempdir().unwrap();
        let store = BotStore::new(directory.path().to_owned());
        for name in ["Zed", "Amy", "Max"] {
            store.apply(new(name)).unwrap();
        }
        let ids: Vec<_> = store
            .load()
            .unwrap()
            .into_iter()
            .map(|bot| bot.id)
            .collect();
        let chat = Uuid::new_v4().to_string();
        store
            .apply(BotEdit::Link {
                bot: ids[1].clone(),
                session: chat.clone(),
            })
            .unwrap();
        store.apply(BotEdit::Pin(ids[2].clone(), true)).unwrap();
        // A pinned Bot has no unpinned neighbor to trade places with.
        let move_up = |id: &String| BotEdit::Move {
            id: id.clone(),
            up: true,
        };
        store.apply(move_up(&ids[2])).unwrap();
        let bots = store.load().unwrap();
        let rows = [BotSession {
            id: chat,
            title: "Fix login".into(),
            waiting: true,
            ..Default::default()
        }];
        let names = |bots: &[BotProfile], sort, query| {
            list_bots(bots, &rows, sort, query, false)
                .iter()
                .map(|bot| bot.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&bots, BotSort::Manual, ""), ["Max", "Zed", "Amy"]);
        assert_eq!(names(&bots, BotSort::Name, ""), ["Max", "Amy", "Zed"]);
        assert_eq!(names(&bots, BotSort::Attention, ""), ["Max", "Amy", "Zed"]);
        assert_eq!(names(&bots, BotSort::Manual, "LOGIN"), ["Amy"]);
        let moved = store.apply(move_up(&ids[1])).unwrap();
        assert_eq!(names(&moved, BotSort::Manual, ""), ["Max", "Amy", "Zed"]);
        let left = store.apply(BotEdit::Delete(ids[1].clone())).unwrap();
        assert_eq!(names(&left, BotSort::Manual, ""), ["Max", "Zed"]);
        assert!(store.apply(BotEdit::Delete(ids[1].clone())).is_err());
    }
}
