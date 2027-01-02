use super::*;
use crate::{
    runtime_catalog::{RuntimeProject, RuntimeWorkspace},
    terminal::{AgentActivityState, AgentContextOverview},
};

const DONE_AT: &str = "2026-12-26T01:02:03.123456789+00:00";

fn done_micros() -> i64 {
    micros(DONE_AT).unwrap()
}

fn session(tab: &str, state: AgentActivityState) -> TerminalSession {
    TerminalSession {
        handle: format!("pty-{tab}"),
        workspace_id: "w".into(),
        tab_id: tab.into(),
        running: true,
        agent_type: Some("codex".into()),
        agent_state: Some(state),
        interrupted: false,
        agent_state_started_at: Some(DONE_AT.into()),
        agent_updated_at: None,
        agent_context: Some(AgentContextOverview {
            goal: "Fix the build".into(),
            ..Default::default()
        }),
        builtin_mcp_status: None,
        shell_family: None,
        awaits_confirmation: false,
        display_agent_type: None,
    }
}

fn item(tab: &str, finished_at: i64, read_at: i64) -> Value {
    json!({"tabId": tab, "sessionId": format!("pty-{tab}"), "agentType": "codex",
        "finishedAt": finished_at, "readAt": read_at, "clearedAt": 0, "interrupted": false,
        "assigned": false, "preview": "The build works", "workspaceId": "w", "title": "Build"})
}

fn list(items: Vec<Value>) -> Value {
    json!({"items": items})
}

fn completion(session: &TerminalSession) -> Option<&str> {
    (session.agent_state == Some(AgentActivityState::Done))
        .then_some(session.agent_state_started_at.as_deref())
        .flatten()
}

fn catalog(is_archived: bool) -> RuntimeCatalog {
    RuntimeCatalog {
        projects: vec![RuntimeProject {
            id: "p".into(),
            name: "Alera".into(),
            root: "p".into(),
        }],
        workspaces: vec![RuntimeWorkspace {
            id: "w".into(),
            project_id: "p".into(),
            name: "main".into(),
            path: "w".into(),
            branch: None,
            is_pinned: false,
            tag_names: Vec::new(),
            tag_ids: Vec::new(),
            section_id: None,
            parent_workspace_id: None,
            is_archived,
        }],
        ..Default::default()
    }
}

fn feed(store: &AgentActivityStore, sessions: &[TerminalSession]) -> Vec<AgentFeedRow> {
    project_agent_feed(
        Some(&catalog(false)),
        sessions,
        store.entries().unwrap(),
        |_| None,
        |_| false,
    )
}

#[test]
fn a_change_shows_at_once_and_an_older_list_cannot_undo_it() {
    let mut store = AgentActivityStore::default();
    let mut receipts = Receipts::new();
    assert!(store.entries().is_none());
    let before = store.revision();
    assert!(store.apply_list(&list(vec![item("a", 10, 0)]), before, &mut receipts));
    assert!(store.entries().unwrap()["a"].unread());

    let asked = store.revision();
    let ticket = store.begin_mark(AgentActivityMark::Read, vec![("a".into(), 10)]);
    assert!(!store.entries().unwrap()["a"].unread());
    assert!(!store.apply_list(&list(vec![item("a", 10, 0)]), asked, &mut receipts));
    store.finish_mark(ticket, true);
    assert!(!store.apply_list(&list(vec![item("a", 10, 0)]), asked, &mut receipts));
    assert!(!store.entries().unwrap()["a"].unread());

    let ticket = store.begin_mark(AgentActivityMark::Clear, vec![("a".into(), 10)]);
    assert!(store.entries().unwrap()["a"].cleared());
    store.finish_mark(ticket, false);
    assert!(
        !store.entries().unwrap()["a"].cleared(),
        "a refused change is undone"
    );
}

#[test]
fn a_mark_never_reaches_a_newer_turn() {
    let mut entry = AgentActivityEntry::deserialize(item("a", 20, 0)).unwrap();
    entry.apply(AgentActivityMark::Read, 10);
    assert!(entry.unread());
    entry.apply(AgentActivityMark::Clear, 10);
    assert!(!entry.cleared());
    entry.apply(AgentActivityMark::Read, 20);
    entry.apply(AgentActivityMark::Unread, 10);
    assert!(!entry.unread());
    entry.apply(AgentActivityMark::Unread, 20);
    assert!(entry.unread());
}

#[test]
fn read_state_follows_the_host_in_both_directions() {
    let mut store = AgentActivityStore::default();
    let mut receipts = Receipts::new();
    let sessions = [session("a", AgentActivityState::Done)];
    let at = done_micros();
    let id: SessionIdentity = ("pty-a".into(), "w".into(), "a".into());

    // Seen here before the Host listed the turn: the Host is told.
    receipts.insert(id.clone(), DONE_AT.into());
    assert!(store.apply_list(&list(vec![item("a", at, 0)]), 0, &mut receipts));
    let seen = store.reconcile_receipts(&sessions, completion, &mut receipts);
    assert_eq!(seen, [("a".to_owned(), at)]);
    let ticket = store.begin_mark(AgentActivityMark::Read, seen);
    assert!(store
        .reconcile_receipts(&sessions, completion, &mut receipts)
        .is_empty());

    // Refused: not repeated until a fresh list arrives.
    store.finish_mark(ticket, false);
    assert!(store
        .reconcile_receipts(&sessions, completion, &mut receipts)
        .is_empty());
    assert!(store.apply_list(
        &list(vec![item("a", at, 0)]),
        store.revision(),
        &mut receipts
    ));
    assert_eq!(
        store
            .reconcile_receipts(&sessions, completion, &mut receipts)
            .len(),
        1
    );

    // Read on the phone, then marked as unread there.
    receipts.clear();
    assert!(store.apply_list(
        &list(vec![item("a", at, at)]),
        store.revision(),
        &mut receipts
    ));
    assert!(store
        .reconcile_receipts(&sessions, completion, &mut receipts)
        .is_empty());
    assert_eq!(receipts[&id], DONE_AT);
    assert!(store.apply_list(
        &list(vec![item("a", at, at - 1)]),
        store.revision(),
        &mut receipts
    ));
    assert!(receipts.is_empty());
    assert!(store
        .reconcile_receipts(&sessions, completion, &mut receipts)
        .is_empty());
}

#[test]
fn only_repeated_failures_drop_what_is_known() {
    let mut store = AgentActivityStore::default();
    store.apply_list(&list(vec![item("a", 10, 0)]), 0, &mut Receipts::new());
    store.fail();
    store.fail();
    assert!(store.entries().is_some());
    store.fail();
    assert!(store.entries().is_none());
}

#[test]
fn the_feed_joins_live_agents_with_finished_turns() {
    let at = done_micros();
    let mut store = AgentActivityStore::default();
    let mut assigned = item("ended", at - 5, at - 5);
    assigned["assigned"] = json!(true);
    let mut cleared = item("cleared", at, at);
    cleared["clearedAt"] = json!(at);
    store.apply_list(
        &list(vec![
            item("done", at, 0),
            item("asks", 1, 1),
            assigned,
            cleared,
        ]),
        0,
        &mut Receipts::new(),
    );
    let sessions = [
        session("works", AgentActivityState::Working),
        session("done", AgentActivityState::Done),
        session("cleared", AgentActivityState::Done),
        session("asks", AgentActivityState::Waiting),
    ];
    let rows = feed(&store, &sessions);
    let summary: Vec<_> = rows
        .iter()
        .map(|row| (row.tab_id.as_str(), row.group, row.unread))
        .collect();
    assert_eq!(
        summary,
        [
            ("asks", AgentFeedGroup::NeedsYou, false),
            ("works", AgentFeedGroup::Working, false),
            ("done", AgentFeedGroup::Finished, true),
            ("ended", AgentFeedGroup::Finished, false),
        ]
    );
    assert_eq!(rows[0].text, "Fix the build");
    assert_eq!(rows[1].title, "codex");
    assert_eq!(rows[2].text, "The build works");
    assert_eq!(rows[2].title, "Build");
    assert!(rows[3].handle.is_none() && rows[3].assigned);
    assert!(rows[2].matches("alera build") && !rows[2].matches("alera phone"));
    assert_eq!(rows.iter().filter(|row| row.wants_attention()).count(), 2);
    assert!(rows[0].clearable().is_none() && rows[2].clearable().is_some());
}

#[test]
fn an_agent_without_a_state_is_not_shown_as_finished() {
    let mut store = AgentActivityStore::default();
    let mut cleared = item("cleared", 7, 7);
    cleared["clearedAt"] = json!(7);
    store.apply_list(
        &list(vec![item("silent", 9, 0), cleared]),
        0,
        &mut Receipts::new(),
    );
    let silent = |tab: &str| TerminalSession {
        agent_state: None,
        agent_state_started_at: None,
        agent_context: None,
        ..session(tab, AgentActivityState::Done)
    };
    let rows = feed(&store, &[silent("silent"), silent("cleared")]);
    let summary: Vec<_> = rows
        .iter()
        .map(|row| (row.tab_id.as_str(), row.group, row.text.as_str(), row.at, row.unread))
        .collect();
    assert_eq!(
        summary,
        [
            ("silent", AgentFeedGroup::Unknown, "The build works", 9, true),
            ("cleared", AgentFeedGroup::Unknown, "", 0, false),
        ]
    );
}

#[test]
fn a_finish_newer_than_the_list_is_unread_but_cannot_be_marked_yet() {
    let mut store = AgentActivityStore::default();
    let mut old = item("a", done_micros() - 1, 0);
    old["clearedAt"] = json!(done_micros() - 1);
    store.apply_list(&list(vec![old]), 0, &mut Receipts::new());
    let sessions = [session("a", AgentActivityState::Done)];
    let rows = feed(&store, &sessions);
    assert!(rows[0].unread && rows[0].finished_at.is_none());
    let seen = project_agent_feed(
        None,
        &sessions,
        store.entries().unwrap(),
        |_| None,
        |_| true,
    );
    assert!(!seen[0].unread);
    assert_eq!(seen[0].workspace, "Worktree w");
}

#[test]
fn archived_and_unknown_workspaces_show_no_ended_agents() {
    let mut store = AgentActivityStore::default();
    store.apply_list(&list(vec![item("a", 10, 0)]), 0, &mut Receipts::new());
    for catalog in [None, Some(catalog(true))] {
        let rows = project_agent_feed(
            catalog.as_ref(),
            &[],
            store.entries().unwrap(),
            |_| None,
            |_| false,
        );
        assert!(rows.is_empty());
    }
}
