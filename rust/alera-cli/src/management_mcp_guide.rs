//! What the management MCP server says about itself when an Agent connects, and
//! which of its tools Claude Code has at hand from the start. Most Agents first
//! see only this text and the names of the tools, and look for the rest when
//! they think they need it.
use crate::management_tool_access::Caller;
use serde_json::{json, Value};

/// The kind of conversation, for the text below.
pub(crate) const CALLER_ENV: &str = "ALERA_MANAGEMENT_MCP_CALLER";
/// Only set for Claude Code, the one program that is known to read the mark.
pub(crate) const LOADS_FIRST_ENV: &str = "ALERA_MANAGEMENT_MCP_LOADS_FIRST";

/// Codex asks that the first 512 characters can stand alone.
#[cfg(test)]
const MAX_CHARS: usize = 512;

const EVERYONE: &str = "Alera is the app you run in. Look here before you use a shell or call something impossible: projects, workspaces, files, tabs, terminals, Agents, sessions, models, quotas, settings and starting Agents. The chat draws mermaid and alera-card.";
const BOT: &str =
    " Also your workers and their reports, earlier group chat messages, todos and schedules.";
const ROOM: &str = " Questions to the user too.";
const LEAD: &str = " Work for other Bots, merge batches, chats handed to you.";
const NOT_LEAD: &str = " You can hand this chat to the lead.";
const RECEIPT: &str = " Something is done only when its receipt or state says so, never while its proposal is pending.";

const EDITOR: &str =
    "You are in the prompt box of an editor. Change the current file only with alera.propose_edit.";

/// `None` is a server that was not told who uses it.
pub(crate) fn guide(caller: Option<Caller>) -> String {
    if caller == Some(Caller::Editor) {
        return EDITOR.to_owned();
    }
    let mut text = EVERYONE.to_owned();
    if let Some(caller) = caller {
        for (applies, part) in [
            (caller != Caller::Plain, BOT),
            (caller.in_room(), ROOM),
            (caller.leads(), LEAD),
            (!caller.leads(), NOT_LEAD),
        ] {
            if applies {
                text.push_str(part);
            }
        }
    }
    text + RECEIPT
}

/// Used in most conversations of a Bot. Each one more is read by every
/// conversation, so this stays short.
const LOADED_FIRST: [&str; 7] = [
    "alera.ask_user",
    "alera.message_worker",
    "alera.propose_worker",
    "alera.list_assignments",
    "alera.get_assignment",
    "alera.accept_assignment",
    // The editor assistant has no tool to search for it with.
    "alera.propose_edit",
];

const LEAD_LOADED_FIRST: [&str; 5] = [
    "alera.upsert_todo",
    "alera.check_assignment",
    "alera.keep_assignment_open",
    "alera.set_schedule",
    "alera.read_terminal_screen",
];

/// Marks what Claude Code loads without a search. The list has only what the
/// conversation can use, so nothing else is marked.
pub(crate) fn mark_loaded_first(catalog: &mut Value, caller: Option<Caller>) {
    let tools = catalog["tools"].as_array_mut().into_iter().flatten();
    let lead = caller.is_some_and(Caller::leads);
    for tool in tools {
        let eager = LOADED_FIRST.iter().any(|name| tool["name"] == *name)
            || (lead && LEAD_LOADED_FIRST.iter().any(|name| tool["name"] == *name));
        if eager {
            tool["_meta"] = json!({"anthropic/alwaysLoad": true});
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::management_tool_access::{catalog_for, check};

    #[test]
    fn the_guide_is_short_and_names_only_what_the_conversation_can_use() {
        for caller in Caller::ALL {
            let text = guide(Some(caller));
            assert!(text.chars().count() <= MAX_CHARS, "{caller:?}");
            for (words, tool) in [
                ("your workers", "alera.message_worker"),
                ("group chat messages", "alera.search_room_messages"),
                ("todos", "alera.upsert_todo"),
                ("Questions to the user", "alera.ask_user"),
                ("other Bots", "alera.assign_bot"),
                ("merge batches", "alera.create_merge_batch"),
                ("handed to you", "alera.read_handed_over_chat"),
                ("to the lead", "alera.hand_to_lead"),
            ] {
                let can = check(caller, tool).is_ok();
                assert_eq!(text.contains(words), can, "{caller:?} {tool}");
            }
        }
        assert_eq!(guide(None), format!("{EVERYONE}{RECEIPT}"));
    }

    #[test]
    fn the_most_used_tools_are_marked_where_they_can_be_used() {
        for caller in Caller::ALL {
            let plain = catalog_for(caller);
            let mut marked = plain.clone();
            mark_loaded_first(&mut marked, Some(caller));
            let mut count = 0;
            for tool in marked["tools"].as_array_mut().unwrap() {
                if let Some(meta) = tool.as_object_mut().unwrap().remove("_meta") {
                    assert_eq!(meta, json!({"anthropic/alwaysLoad": true}));
                    count += 1;
                }
            }
            let allowed = LOADED_FIRST
                .iter()
                .chain(LEAD_LOADED_FIRST.iter().filter(|_| caller.leads()));
            let allowed = allowed.filter(|tool| check(caller, tool).is_ok());
            assert_eq!(count, allowed.count());
            assert_eq!(marked, plain, "nothing else changed");
            if caller.leads() {
                let bytes: usize = plain["tools"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|tool| LEAD_LOADED_FIRST.iter().any(|name| tool["name"] == *name))
                    .map(|tool| tool.to_string().len())
                    .sum();
                println!("Additional eager lead tool definitions: {bytes} serialized bytes");
            }
        }
    }
}
