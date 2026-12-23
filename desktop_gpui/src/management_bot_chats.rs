//! A Bot owns its conversations. This module opens them on the Runtime Host.
use crate::management_bots::{bot_chats, BotProfile, BotSession};
use serde_json::{json, Value};
use std::io;

pub const AGENT_UNAVAILABLE: &str =
    "The Agent of this Bot is not available on this computer. Edit the Bot to choose another.";
pub const NO_AGENT: &str = "No Agent is ready to use. Install and sign in to one first.";
pub const CHAT_NOT_READY: &str = "Could not open the chat. Select the Bot to try again.";
pub const PURPOSE_NOT_SHARED: &str =
    "The purpose of this Bot could not be shared with its Agent. Restart Alera and open the Bot again.";
pub const CHAT_BUSY: &str =
    "Could not remove the chat. Wait for its current reply, then try again.";

pub type Request<'a> = &'a dyn Fn(&str, Value) -> io::Result<Value>;

/// The default Agent of the user comes first when it can be used.
pub fn available_agents(request: Request) -> io::Result<Vec<String>> {
    let value = request("providers", json!({}))?;
    let mut agents: Vec<String> = value["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["available"] == true)
        .filter_map(|row| row["provider"].as_str())
        .filter(|id| !id.is_empty() && id.len() <= 64)
        .map(str::to_owned)
        .collect();
    agents.sort();
    agents.dedup();
    let preferences = request("preferences", json!({}))?;
    if let Some(index) = preferences["preferences"]["defaultProvider"]
        .as_str()
        .and_then(|chosen| agents.iter().position(|agent| agent == chosen))
    {
        agents[..=index].rotate_right(1);
    }
    Ok(agents)
}

pub fn read_chats(request: Request) -> io::Result<Vec<BotSession>> {
    bot_chats(&request("sessions", json!({"includeArchived":true}))?)
}

fn update(request: Request, chat: &BotSession, archived: bool) -> Result<(), &'static str> {
    request(
        "updateSession",
        json!({
            "managementSessionId":chat.id, "expectedRevision":chat.revision,
            "title":chat.title, "pinned":chat.pinned, "archived":archived
        }),
    )
    .map(|_| ())
    .map_err(|_| if archived { CHAT_BUSY } else { CHAT_NOT_READY })
}

/// A Host older than this app has no instructions. The chat still works.
pub fn share_purpose(request: Request, bot: &BotProfile, chat: &str) -> Option<&'static str> {
    request(
        "setSessionInstructions",
        json!({
            "managementSessionId":chat, "botId":bot.id,
            "name":bot.name, "purpose":bot.shared_purpose()
        }),
    )
    .err()
    .map(|_| PURPOSE_NOT_SHARED)
}

/// Opens the exact conversation, never a substitute. A reserved ID that the
/// Host has not seen is created under that same ID, so retries never duplicate.
/// Success may still carry a warning.
pub fn prepare_chat(
    request: Request,
    bot: &BotProfile,
    chat: &str,
    title: &str,
) -> Result<Option<&'static str>, &'static str> {
    let known = read_chats(request).map_err(|_| CHAT_NOT_READY)?;
    match known.iter().find(|row| row.id == chat) {
        Some(row) if row.archived => update(request, row, false)?,
        Some(_) => {}
        None => {
            let agents = available_agents(request).map_err(|_| CHAT_NOT_READY)?;
            let provider = match &bot.provider {
                Some(chosen) if agents.contains(chosen) => chosen,
                Some(_) => return Err(AGENT_UNAVAILABLE),
                None => agents.first().ok_or(NO_AGENT)?,
            };
            let preferences = request("preferences", json!({})).map_err(|_| CHAT_NOT_READY)?;
            let created = request(
                "createSession",
                json!({
                    "managementSessionId":chat, "provider":provider, "title":title,
                    "mcpEnabled":preferences["preferences"]["mcpEnabled"] != false
                }),
            )
            .map_err(|_| CHAT_NOT_READY)?;
            if created["record"]["id"].as_str() != Some(chat) {
                return Err(CHAT_NOT_READY);
            }
        }
    }
    Ok(share_purpose(request, bot, chat))
}

/// Archives on the Host before anything local changes, so a failure never
/// orphans a conversation.
pub fn archive_chats(request: Request, chats: &[String]) -> Result<(), &'static str> {
    if chats.is_empty() {
        return Ok(());
    }
    let known = read_chats(request).map_err(|_| CHAT_BUSY)?;
    known
        .iter()
        .filter(|row| !row.archived && chats.contains(&row.id))
        .try_for_each(|row| update(request, row, true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const CHAT: &str = "20000000-0000-4000-8000-000000000002";
    const OTHER: &str = "30000000-0000-4000-8000-000000000003";

    struct Host {
        rows: RefCell<Vec<Value>>,
        calls: RefCell<Vec<(String, Value)>>,
        refuse: &'static str,
    }

    impl Host {
        fn new(rows: Vec<Value>, refuse: &'static str) -> Self {
            Self {
                rows: RefCell::new(rows),
                calls: RefCell::default(),
                refuse,
            }
        }
        fn request(&self, method: &str, payload: Value) -> io::Result<Value> {
            self.calls
                .borrow_mut()
                .push((method.into(), payload.clone()));
            if method == self.refuse {
                return Err(io::Error::other("refused"));
            }
            Ok(match method {
                "sessions" => json!({"items":*self.rows.borrow()}),
                "providers" => json!({"items":[
                    {"provider":"codex","available":true},
                    {"provider":"claude","available":true},
                    {"provider":"pi","available":false}
                ]}),
                "preferences" => json!({"preferences":{"mcpEnabled":true,"defaultProvider":"codex"}}),
                "createSession" => {
                    let row = row(payload["managementSessionId"].as_str().unwrap(), false);
                    self.rows.borrow_mut().push(row.clone());
                    row
                }
                _ => json!({}),
            })
        }
        fn payloads(&self, method: &str) -> Vec<Value> {
            self.calls
                .borrow()
                .iter()
                .filter(|(name, _)| name == method)
                .map(|(_, payload)| payload.clone())
                .collect()
        }
    }

    fn row(id: &str, archived: bool) -> Value {
        json!({"record":{"id":id,"title":"Scout","archived":archived,"revision":3,"pinned":true},
            "live":{"phase":"stopped"}})
    }

    fn bot(provider: Option<&str>) -> BotProfile {
        BotProfile {
            id: "10000000-0000-4000-8000-000000000001".into(),
            name: "Scout".into(),
            purpose: "Watch CI".into(),
            session_ids: vec![CHAT.into()],
            provider: provider.map(str::to_owned),
            shares_purpose: Some(true),
            ..Default::default()
        }
    }

    #[test]
    fn a_reserved_chat_is_created_once_under_its_own_id_and_never_started() {
        let host = Host::new(vec![row(OTHER, false)], "");
        let request = |method: &str, payload| host.request(method, payload);
        for _ in 0..2 {
            assert_eq!(prepare_chat(&request, &bot(None), CHAT, "Scout"), Ok(None));
        }
        assert_eq!(
            host.payloads("createSession"),
            [json!({"managementSessionId":CHAT,"provider":"codex","title":"Scout","mcpEnabled":true})]
        );
        let shared = host.payloads("setSessionInstructions");
        assert_eq!(shared.len(), 2);
        assert_eq!(shared[0]["purpose"], "Watch CI");
        // A Bot from an earlier version keeps its note until the user agrees.
        let mut earlier = bot(None);
        earlier.shares_purpose = None;
        assert!(earlier.needs_purpose_choice());
        prepare_chat(&request, &earlier, CHAT, "Scout").unwrap();
        assert_eq!(host.payloads("setSessionInstructions")[2]["purpose"], "");
        assert!(host.payloads("startSession").is_empty());
        assert!(host.payloads("updateSession").is_empty());
    }

    #[test]
    fn a_missing_agent_or_an_older_host_is_explained() {
        let host = Host::new(vec![], "");
        let request = |method: &str, payload| host.request(method, payload);
        assert_eq!(
            prepare_chat(&request, &bot(Some("pi")), CHAT, "Scout"),
            Err(AGENT_UNAVAILABLE)
        );
        assert!(host.payloads("createSession").is_empty());
        let older = Host::new(vec![row(CHAT, false)], "setSessionInstructions");
        let request = |method: &str, payload| older.request(method, payload);
        assert_eq!(
            prepare_chat(&request, &bot(None), CHAT, "Scout"),
            Ok(Some(PURPOSE_NOT_SHARED))
        );
    }

    #[test]
    fn archiving_touches_only_the_chats_of_the_bot() {
        let host = Host::new(vec![row(CHAT, false), row(OTHER, false)], "");
        let request = |method: &str, payload| host.request(method, payload);
        archive_chats(&request, &[CHAT.into()]).unwrap();
        assert_eq!(
            host.payloads("updateSession"),
            [json!({"managementSessionId":CHAT,"expectedRevision":3,"title":"Scout","pinned":true,"archived":true})]
        );
        let busy = Host::new(vec![row(CHAT, false)], "updateSession");
        let request = |method: &str, payload| busy.request(method, payload);
        assert_eq!(archive_chats(&request, &[CHAT.into()]), Err(CHAT_BUSY));
        let archived = Host::new(vec![row(CHAT, true)], "");
        let request = |method: &str, payload| archived.request(method, payload);
        prepare_chat(&request, &bot(None), CHAT, "Scout").unwrap();
        assert_eq!(archived.payloads("updateSession")[0]["archived"], false);
    }
}
