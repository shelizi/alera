//! A Bot owns its conversations. This module opens them on the Runtime Host.
use crate::management_bots::{bot_chats, BotProfile, BotSession};
use serde_json::{json, Value};
use std::io;

pub const AGENT_UNAVAILABLE: &str =
    "The Agent of this Bot is not available on this computer. Edit the Bot to choose another.";
pub const NO_AGENT: &str = "No Agent is ready to use. Install and sign in to one first.";
pub const CHAT_NOT_READY: &str = "Could not open the chat. Select the Bot to try again.";
pub const CHAT_BUSY: &str =
    "Could not remove the chat. Wait for its current reply, then try again.";

pub const AGENT_NOT_CHANGED: &str =
    "Could not change the Agent. Wait for the current reply, then try again.";

pub type Request<'a> = &'a dyn Fn(&str, Value) -> io::Result<Value>;

/// The default Agent of the user comes first when it can be used.
pub fn available_agents(request: Request) -> io::Result<Vec<String>> {
    agent_choices(request).map(|(agents, _)| agents)
}

/// An Agent that is offered but cannot start yet.
#[derive(Clone, Debug, PartialEq)]
pub struct MissingAdapter {
    pub provider: String,
    /// What helps, for a terminal.
    pub command: Option<String>,
    /// What is wrong with the program of the vendor. Null when only an ACP
    /// adapter is missing, or on an older Host.
    pub problem: Value,
}

impl MissingAdapter {
    /// The Host asks the program again, so it may be ready in a moment.
    pub fn passing(&self) -> bool {
        self.problem["problem"] == "unanswered"
    }
}

/// The command is pasted into a shell, so nothing but plain words.
fn plain(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 128
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"@/-_. ".contains(&b))
}

/// Claude Code and Codex are always listed; another Agent only when its own
/// command line is already installed. A saved adapter path that no longer
/// exists is a settings problem, which an installation would not fix.
pub fn missing_adapters(providers: &Value) -> Vec<MissingAdapter> {
    providers["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let discovery = &row["discovery"];
            let provider = row["provider"].as_str()?;
            let problem = &row["nativeProblem"];
            if row["available"] == false && problem.is_object() {
                let command = problem["command"].as_str().filter(|text| plain(text));
                return Some(MissingAdapter {
                    provider: provider.to_owned(),
                    command: command.map(str::to_owned),
                    problem: problem.clone(),
                });
            }
            let package = discovery["adapterPackage"].as_str()?;
            let wanted =
                matches!(provider, "claude" | "codex") || discovery["cliAvailable"] == true;
            (row["available"] == false
                && plain(package)
                && wanted
                && discovery["status"] != "configuredPathUnavailable")
                .then(|| MissingAdapter {
                    provider: provider.to_owned(),
                    command: Some(format!("npm install -g {package}")),
                    problem: Value::Null,
                })
        })
        .collect()
}

pub fn agent_choices(request: Request) -> io::Result<(Vec<String>, Vec<MissingAdapter>)> {
    let value = request("providers", json!({}))?;
    let missing = missing_adapters(&value);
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
    Ok((agents, missing))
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

/// Opens the exact conversation, never a substitute. A reserved ID that the
/// Host has not seen is created under that same ID, so retries never duplicate.
/// The Host gives the chat its instructions.
pub fn prepare_chat(
    request: Request,
    bot: &BotProfile,
    chat: &str,
    title: &str,
) -> Result<(), &'static str> {
    let known = read_chats(request).map_err(|_| CHAT_NOT_READY)?;
    match known.iter().find(|row| row.id == chat) {
        Some(row) if row.archived => update(request, row, false),
        Some(_) => Ok(()),
        None => {
            let agents = available_agents(request).map_err(|_| CHAT_NOT_READY)?;
            let provider = match &bot.provider {
                Some(chosen) if agents.contains(chosen) => chosen,
                Some(_) => return Err(AGENT_UNAVAILABLE),
                None => agents.first().ok_or(NO_AGENT)?,
            };
            let created = request(
                "createBotSession",
                json!({
                    "botId":bot.id, "managementSessionId":chat,
                    "provider":provider, "title":title
                }),
            )
            .map_err(|_| CHAT_NOT_READY)?;
            if created["record"]["id"].as_str() == Some(chat) {
                Ok(())
            } else {
                Err(CHAT_NOT_READY)
            }
        }
    }
}

/// The new Agent reads the earlier conversation before its first answer. The
/// revision is read again, because the reply of a failed attempt can be lost.
pub fn change_agent(request: Request, chat: &str, provider: &str) -> Result<(), &'static str> {
    let current = || {
        read_chats(request)
            .ok()
            .and_then(|rows| rows.into_iter().find(|row| row.id == chat))
            .ok_or(AGENT_NOT_CHANGED)
    };
    let known = current()?;
    if known.provider == provider {
        return Ok(());
    }
    let changed = request(
        "switchAgent",
        json!({"managementSessionId":chat,"expectedRevision":known.revision,"provider":provider}),
    );
    if changed.is_ok() || current()?.provider == provider {
        Ok(())
    } else {
        Err(AGENT_NOT_CHANGED)
    }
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

    #[test]
    fn agents_without_an_adapter_stay_visible_with_their_install_command() {
        let row = |provider: &str, available: bool, cli: bool, status: &str, package: &str| {
            json!({"provider":provider,"available":available,"discovery":{
                "status":status,"cliAvailable":cli,"adapterPackage":package}})
        };
        let missing = missing_adapters(&json!({"items":[
            row("claude", false, false, "adapterMissing", "@agentclientprotocol/claude-agent-acp"),
            row("codex", false, true, "cliOnly", "@agentclientprotocol/codex-acp"),
            row("pi", false, false, "adapterMissing", "@openma/pi-acp"),
            row("codex", true, true, "available", "@agentclientprotocol/codex-acp"),
            row("codex", false, true, "configuredPathUnavailable", "@agentclientprotocol/codex-acp"),
            row("claude", false, true, "cliOnly", "adapter; other command"),
            {"provider":"devin","available":false}
        ]}));
        assert_eq!(
            missing.iter().map(|row| row.provider.as_str()).collect::<Vec<_>>(),
            ["claude", "codex"]
        );
        assert_eq!(
            missing[1].command.as_deref(),
            Some("npm install -g @agentclientprotocol/codex-acp")
        );
    }

    #[test]
    fn an_agent_says_what_is_wrong_with_its_program() {
        let row = |problem: Value| {
            json!({"provider":"codex","available":false,"nativeProblem":problem,
                "discovery":{"status":"cliOnly","cliAvailable":true,
                    "adapterPackage":"@agentclientprotocol/codex-acp"}})
        };
        let missing = missing_adapters(&json!({"items":[
            row(json!({"problem":"outdated","found":"0.170.0","needed":"0.178.0","command":"codex update"})),
            row(json!({"problem":"unanswered","command":null})),
            row(json!({"problem":"missing","command":"codex; other"})),
        ]}));
        assert_eq!(missing[0].command.as_deref(), Some("codex update"));
        assert!(missing[1].passing() && missing[1].command.is_none());
        assert_eq!(missing[2].command, None);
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
                "preferences" => {
                    json!({"preferences":{"mcpEnabled":true,"defaultProvider":"codex"}})
                }
                "createBotSession" => {
                    let row = row(payload["managementSessionId"].as_str().unwrap(), false);
                    self.rows.borrow_mut().push(row.clone());
                    row
                }
                "switchAgent" => {
                    self.rows.borrow_mut()[0]["record"]["provider"] = payload["provider"].clone();
                    json!({})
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
            assert_eq!(prepare_chat(&request, &bot(None), CHAT, "Scout"), Ok(()));
        }
        assert_eq!(
            host.payloads("createBotSession"),
            [
                json!({"botId":bot(None).id,"managementSessionId":CHAT,"provider":"codex","title":"Scout"})
            ]
        );
        assert!(host.payloads("startSession").is_empty());
        assert!(host.payloads("updateSession").is_empty());
    }

    #[test]
    fn a_missing_agent_or_a_refusal_is_explained() {
        let host = Host::new(vec![], "");
        let request = |method: &str, payload| host.request(method, payload);
        assert_eq!(
            prepare_chat(&request, &bot(Some("pi")), CHAT, "Scout"),
            Err(AGENT_UNAVAILABLE)
        );
        assert!(host.payloads("createBotSession").is_empty());
        let refused = Host::new(vec![], "createBotSession");
        let request = |method: &str, payload| refused.request(method, payload);
        assert_eq!(
            prepare_chat(&request, &bot(None), CHAT, "Scout"),
            Err(CHAT_NOT_READY)
        );
    }

    #[test]
    fn another_agent_takes_over_the_same_chat_only_when_the_host_agrees() {
        let host = Host::new(vec![row(CHAT, false)], "");
        let request = |method: &str, payload| host.request(method, payload);
        for _ in 0..2 {
            change_agent(&request, CHAT, "claude").unwrap();
        }
        assert_eq!(
            host.payloads("switchAgent"),
            [json!({"managementSessionId":CHAT,"expectedRevision":3,"provider":"claude"})]
        );
        let busy = Host::new(vec![row(CHAT, false)], "switchAgent");
        let request = |method: &str, payload| busy.request(method, payload);
        assert_eq!(
            change_agent(&request, CHAT, "claude"),
            Err(AGENT_NOT_CHANGED)
        );
        assert_eq!(
            change_agent(&request, OTHER, "claude"),
            Err(AGENT_NOT_CHANGED)
        );
    }

    #[test]
    fn archiving_touches_only_the_chats_of_the_bot() {
        let host = Host::new(vec![row(CHAT, false), row(OTHER, false)], "");
        let request = |method: &str, payload| host.request(method, payload);
        archive_chats(&request, &[CHAT.into()]).unwrap();
        assert_eq!(
            host.payloads("updateSession"),
            [
                json!({"managementSessionId":CHAT,"expectedRevision":3,"title":"Scout","pinned":true,"archived":true})
            ]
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
