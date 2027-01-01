//! What another computer may ask for as a task, and the checks and limits it
//! has to pass before anything is stored or started.
use super::peer_files::{
    is_canonical_uuid, is_secret_peer_file, is_sha256_hex, PEER_FILES_MAX_PER_MESSAGE,
    PEER_FILE_MAX_BYTES,
};
use crate::terminal_host::peer_access::scope::Catalog;
use alera_core::runtime::PeerActor;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;

/// What the lead may write about a task, beside the task itself.
pub(super) const MAX_BACKGROUND_BYTES: usize = 4096;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AttachmentManifest {
    pub(super) file_id: String,
    pub(super) name: String,
    pub(super) size: u64,
    pub(super) sha256: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Task {
    pub(super) command_id: String,
    pub(super) project_id: String,
    pub(super) workspace_id: String,
    pub(super) profile_id: String,
    pub(super) text: String,
    #[serde(default)]
    pub(super) attachments: Option<Vec<AttachmentManifest>>,
    /// Who gave it out. An older Alera does not say it.
    #[serde(default)]
    pub(super) origin: Option<PeerActor>,
    /// What the lead of the other computer wrote about it.
    #[serde(default)]
    pub(super) background: Option<String>,
    /// For this start only. Sent only to a computer that says it takes them.
    #[serde(default)]
    pub(super) model: Option<String>,
    #[serde(default)]
    pub(super) effort: Option<String>,
}
pub(super) fn task(body: Value) -> Result<Task, &'static str> {
    let t: Task = serde_json::from_value(body).map_err(|_| "invalid_request")?;
    if [&t.project_id, &t.workspace_id, &t.profile_id]
        .iter()
        .any(|id| id.is_empty() || id.len() > 256 || id.trim() != id.as_str())
        || t.text.len() > 4096
        || super::room_requests::check_peer_task_text(&t.command_id, &t.text).is_err()
    {
        return Err("invalid_request");
    }
    let plain = |c: char| !c.is_control() || matches!(c, '\n' | '\r' | '\t');
    if t.background.as_ref().is_some_and(|text| {
        t.origin != Some(PeerActor::Lead)
            || text.trim().is_empty()
            || text.len() > MAX_BACKGROUND_BYTES
            || !text.chars().all(plain)
    }) {
        return Err("invalid_request");
    }
    let chosen = [&t.model, &t.effort].into_iter().flatten();
    if !chosen.into_iter().all(|value| is_choice(value)) {
        return Err("invalid_request");
    }
    check_manifests(t.attachments.as_deref().unwrap_or_default())?;
    Ok(t)
}

/// The name of a model or a thinking level, as it may travel.
pub(super) fn is_choice(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 256 && !value.chars().any(char::is_control)
}

pub(super) fn check_manifests(files: &[AttachmentManifest]) -> Result<(), &'static str> {
    if files.len() > PEER_FILES_MAX_PER_MESSAGE {
        return Err("too_many_files");
    }
    let mut seen = HashSet::new();
    for file in files {
        if !is_canonical_uuid(&file.file_id)
            || !seen.insert(file.file_id.as_str())
            || !is_sha256_hex(&file.sha256)
            || file.name.trim().is_empty()
            || file.name.len() > 512
        {
            return Err("invalid_request");
        }
        if file.size == 0 {
            return Err("empty_file");
        }
        if file.size > PEER_FILE_MAX_BYTES {
            return Err("file_too_large");
        }
        if is_secret_peer_file(&file.name, None, None) {
            return Err("secret_file");
        }
    }
    Ok(())
}

pub(super) fn has_attachments(t: &Task) -> bool {
    t.attachments
        .as_ref()
        .is_some_and(|files| !files.is_empty())
}

pub(super) fn authorize(c: &Catalog, t: &Task) -> Result<(), &'static str> {
    let project = c
        .projects
        .iter()
        .find(|p| p.id == t.project_id)
        .ok_or("project_denied")?;
    if !project.worktrees.iter().any(|w| w.id == t.workspace_id) {
        return Err("workspace_denied");
    }
    if !c.profiles.iter().any(|p| p.id == t.profile_id) {
        return Err("profile_denied");
    }
    Ok(())
}

pub(super) fn capacity(c: &Catalog, (active, today): (i64, i64)) -> Result<(), &'static str> {
    if active >= i64::from(c.max_concurrent) {
        return Err("busy");
    }
    if today >= i64::from(c.daily_limit) {
        return Err("daily_limit");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal_host::peer_access::scope::*;
    use serde_json::json;

    fn request() -> Value {
        json!({"commandId":uuid::Uuid::new_v4().to_string(),"projectId":"p","workspaceId":"w","profileId":"a","text":"task"})
    }
    #[test]
    fn peer_rejects_extra_authority_and_invalid_attachments() {
        for field in ["projectId", "workspaceId", "profileId"] {
            let mut body = request();
            body[field] = json!(" id ");
            assert!(task(body).is_err());
        }
        for field in [
            "accountId",
            "source",
            "runtimeId",
            "publicKey",
            "model",
            "effort",
            "command",
            "path",
            "profileRevision",
            "approved",
        ] {
            let mut body = request();
            body[field] = json!(true);
            assert!(task(body).is_err());
        }
        let valid_file = json!({
            "fileId": uuid::Uuid::new_v4().to_string(),
            "name": "shot.png",
            "size": 128,
            "sha256": "a".repeat(64),
        });
        let mut ok = request();
        ok["attachments"] = json!([valid_file.clone()]);
        assert!(task(ok).is_ok());

        let mut with_path = request();
        let mut bad = valid_file.clone();
        bad["path"] = json!("/etc/passwd");
        with_path["attachments"] = json!([bad]);
        assert!(task(with_path).is_err());

        let mut secret = request();
        let mut bad = valid_file.clone();
        bad["name"] = json!(".env.local");
        secret["attachments"] = json!([bad]);
        assert_eq!(task(secret).err(), Some("secret_file"));

        let mut too_big = request();
        let mut bad = valid_file.clone();
        bad["size"] = json!(PEER_FILE_MAX_BYTES + 1);
        too_big["attachments"] = json!([bad]);
        assert_eq!(task(too_big).err(), Some("file_too_large"));

        let mut empty = request();
        let mut bad = valid_file.clone();
        bad["size"] = json!(0);
        empty["attachments"] = json!([bad]);
        assert_eq!(task(empty).err(), Some("empty_file"));

        let mut too_many = request();
        let many: Vec<Value> = (0..=PEER_FILES_MAX_PER_MESSAGE)
            .map(|_| {
                json!({
                    "fileId": uuid::Uuid::new_v4().to_string(),
                    "name": "a.txt",
                    "size": 1,
                    "sha256": "b".repeat(64),
                })
            })
            .collect();
        too_many["attachments"] = json!(many);
        assert_eq!(task(too_many).err(), Some("too_many_files"));

        for text in ["".to_string(), "x".repeat(4097)] {
            let mut body = request();
            body["text"] = json!(text);
            assert!(task(body).is_err());
        }
    }
    #[test]
    fn peer_requires_all_three_grants_and_both_limits() {
        let mut c = Catalog {
            max_concurrent: 2,
            daily_limit: 20,
            ..Default::default()
        };
        let t = task(request()).unwrap();
        assert_eq!(authorize(&c, &t), Err("project_denied"));
        c.projects.push(CatalogProject {
            id: "p".into(),
            name: String::new(),
            worktrees: vec![],
        });
        assert_eq!(authorize(&c, &t), Err("workspace_denied"));
        c.projects[0].worktrees.push(CatalogWorktree {
            id: "w".into(),
            name: String::new(),
        });
        assert_eq!(authorize(&c, &t), Err("profile_denied"));
        c.profiles.push(CatalogProfile {
            id: "a".into(),
            name: String::new(),
            agent_type: "codex".into(),
        });
        assert!(authorize(&c, &t).is_ok());
        assert_eq!(capacity(&c, (2, 3)), Err("busy"));
        assert_eq!(capacity(&c, (1, 20)), Err("daily_limit"));
        assert!(capacity(&c, (1, 19)).is_ok());
    }
}
