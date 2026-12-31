//! Which conversation may use which tool of Alera. The list an Agent gets and
//! the check when it uses a tool both ask here, so they cannot differ. This is
//! no replacement for the checks of the tools themselves, which stay.
//!
//! What changes with every turn, such as work of the lead that must not be
//! handed on, is refused when a tool is used and never changes the list.
use serde_json::Value;

/// The kind of conversation an Agent answers in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum Caller {
    /// A conversation without a Bot.
    #[default]
    Plain,
    /// A chat of a Bot that the group chat does not use.
    Bot,
    /// The chat a Bot answers the group chat in.
    RoomBot,
    /// Another chat of the lead.
    Lead,
    /// The chat the lead answers the group chat in.
    RoomLead,
}

impl Caller {
    pub(crate) const ALL: [Self; 5] = [
        Self::Plain,
        Self::Bot,
        Self::RoomBot,
        Self::Lead,
        Self::RoomLead,
    ];

    pub(crate) fn new(is_bot: bool, leads: bool, in_room: bool) -> Self {
        match (is_bot, leads, in_room) {
            (false, ..) => Self::Plain,
            (true, false, false) => Self::Bot,
            (true, false, true) => Self::RoomBot,
            (true, true, false) => Self::Lead,
            (true, true, true) => Self::RoomLead,
        }
    }

    fn leads(self) -> bool {
        matches!(self, Self::Lead | Self::RoomLead)
    }

    fn in_room(self) -> bool {
        matches!(self, Self::RoomBot | Self::RoomLead)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Need {
    Nothing,
    Bot,
    /// It shows or asks something in the group chat.
    RoomChat,
    Lead,
    /// Whoever has a lead other than itself.
    NotLead,
    /// The lead, and what it asks appears in the group chat.
    RoomLead,
}

/// None for a tool nobody sorted. It is then neither listed nor carried out.
fn need(tool: &str) -> Option<Need> {
    Some(match tool {
        "alera.list_projects"
        | "alera.list_workspaces"
        | "alera.list_tabs"
        | "alera.list_terminals"
        | "alera.list_agent_profiles"
        | "alera.search_agent_sessions"
        | "alera.list_settings"
        | "alera.get_setting"
        | "alera.propose_settings"
        | "alera.propose_open_terminal"
        | "alera.propose_worker"
        | "alera.propose_agent_message"
        | "alera.propose_terminal_input"
        | "alera.read_terminal_output"
        | "alera.propose_resume_session"
        | "alera.get_action_status"
        | "alera.list_agents"
        | "alera.list_agent_quotas"
        | "alera.list_agent_models"
        | "alera.get_context"
        | "alera.read_tab"
        | "alera.search_tabs"
        | "alera.search_files"
        | "alera.open_file"
        | "alera.reveal_file"
        | "alera.focus_workspace"
        | "alera.create_workspace"
        | "alera.select_tab"
        | "alera.open_git_graph"
        | "alera.compare_branches"
        | "alera.search_agents"
        | "alera.get_agent_activity"
        | "alera.read_agent_output"
        | "alera.focus_agent"
        | "alera.send_agent_message"
        | "alera.get_agent_message_status"
        | "alera.update_setting"
        | "alera.open_settings" => Need::Nothing,
        "alera.follow_agent"
        | "alera.unfollow_agent"
        | "alera.message_worker"
        | "alera.withdraw_question"
        | "alera.list_assignments"
        | "alera.get_assignment"
        | "alera.accept_assignment"
        | "alera.stop_assignment"
        | "alera.keep_assignment_open"
        | "alera.list_sent_messages"
        | "alera.cancel_sent_message"
        | "alera.reorder_sent_messages"
        | "alera.set_requirement_state"
        | "alera.check_assignment"
        | "alera.get_assignment_changes"
        | "alera.get_agent_model"
        | "alera.set_agent_model"
        | "alera.get_health"
        | "alera.rename_work"
        | "alera.list_bots"
        | "alera.search_room_messages"
        | "alera.read_room_message"
        | "alera.list_schedules"
        | "alera.set_schedule"
        | "alera.delete_schedule"
        | "alera.list_todos"
        | "alera.upsert_todo"
        | "alera.delete_todo" => Need::Bot,
        "alera.show_terminal" | "alera.show_changes" | "alera.ask_user" | "alera.close_agent" => {
            Need::RoomChat
        }
        "alera.assign_bot"
        | "alera.create_merge_batch"
        | "alera.list_merge_batches"
        | "alera.add_merge_batch_branch"
        | "alera.record_merge_check"
        | "alera.get_merge_batch"
        | "alera.merge_batch_branch"
        | "alera.read_terminal_screen"
        | "alera.send_agent_keys"
        | "alera.read_handed_over_chat" => Need::Lead,
        "alera.hand_to_lead" => Need::NotLead,
        "alera.propose_bot_creation" => Need::RoomLead,
        _ => return None,
    })
}

/// Why this conversation cannot use the tool.
pub(crate) fn check(caller: Caller, tool: &str) -> Result<(), &'static str> {
    let (allowed, reason) = match need(tool).ok_or("Unknown management tool")? {
        Need::Nothing => return Ok(()),
        Need::Bot => (
            caller != Caller::Plain,
            "Only a chat of a Bot can use this tool.",
        ),
        Need::RoomChat => (
            caller.in_room(),
            "Only a chat of the group chat can use this tool.",
        ),
        Need::Lead => (
            caller.leads(),
            "Only the lead of the group chat can use this tool.",
        ),
        Need::NotLead => (
            !caller.leads(),
            "You are the lead of the group chat, so there is nobody to hand this over to.",
        ),
        Need::RoomLead => (
            caller == Caller::RoomLead,
            "Only the lead of the group chat can use this tool, and only in its chat there.",
        ),
    };
    allowed.then_some(()).ok_or(reason)
}

/// Whether it matters at all who uses the tool.
pub(crate) fn is_for_everyone(tool: &str) -> bool {
    need(tool) == Some(Need::Nothing)
}

/// The tools of one kind of conversation. They keep the order of the whole
/// catalog, so an Agent whose tools stay the same reads the same text again.
pub(crate) fn catalog_for(caller: Caller) -> Value {
    let mut catalog = crate::management_mcp::catalog();
    if let Some(tools) = catalog["tools"].as_array_mut() {
        tools.retain(|tool| {
            let name = tool["name"].as_str().unwrap_or_default();
            check(caller, name).is_ok()
        });
    }
    catalog
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(catalog: &Value) -> Vec<String> {
        let tools = catalog["tools"].as_array().unwrap().iter();
        tools
            .map(|tool| tool["name"].as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn every_tool_is_sorted() {
        for tool in names(&crate::management_mcp::catalog()) {
            assert!(need(&tool).is_some(), "sort {tool} in `need`");
        }
        assert!(check(Caller::RoomLead, "alera.not_sorted").is_err());
    }

    /// The server of an Agent carries these out itself.
    #[test]
    fn the_tools_shared_with_terminals_are_for_everyone() {
        for tool in crate::mcp::tool_definitions() {
            let name = tool["name"].as_str().unwrap();
            if crate::mcp::supported_tool(name) {
                assert!(is_for_everyone(name), "{name} is not checked by the Host");
            }
        }
    }

    #[test]
    fn the_list_is_what_the_check_allows_in_a_fixed_order() {
        let all = names(&crate::management_mcp::catalog());
        for caller in Caller::ALL {
            let shown = names(&catalog_for(caller));
            let allowed: Vec<_> = all
                .iter()
                .filter(|tool| check(caller, tool).is_ok())
                .cloned()
                .collect();
            assert_eq!(shown, allowed, "{caller:?}");
            assert_eq!(catalog_for(caller), catalog_for(caller));
        }
    }

    #[test]
    fn nobody_is_shown_a_tool_that_always_refuses() {
        let has = |caller, tool: &str| names(&catalog_for(caller)).iter().any(|name| name == tool);
        for caller in Caller::ALL {
            assert!(has(caller, "alera.propose_worker"));
            let leads = caller.leads();
            assert_eq!(has(caller, "alera.assign_bot"), leads);
            assert_eq!(has(caller, "alera.merge_batch_branch"), leads);
            assert_eq!(has(caller, "alera.read_handed_over_chat"), leads);
            assert_eq!(has(caller, "alera.hand_to_lead"), !leads);
            assert_eq!(has(caller, "alera.list_todos"), caller != Caller::Plain);
            assert_eq!(has(caller, "alera.ask_user"), caller.in_room());
            let proposes = caller == Caller::RoomLead;
            assert_eq!(has(caller, "alera.propose_bot_creation"), proposes);
        }
    }
}
