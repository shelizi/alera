use super::{pairing::*, scope::*, *};
use crate::terminal_host::relay_runtime_auth::{decode_fixed, encode};
use alera_core::runtime::{AgentProfile, Project, ProjectKind};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

const OWN: (&str, &str) = ("studio", "studio-key");

fn peer(id: &str, key: &str) -> PeerIdentity {
    PeerIdentity {
        account_id: "account".into(),
        runtime_id: id.into(),
        public_key: key.into(),
    }
}
fn set<const N: usize>(ids: [&str; N]) -> BTreeSet<String> {
    ids.map(String::from).into()
}
fn profile(id: &str, agent: &str, mode: &str, config: Value, command: &str) -> AgentProfile {
    serde_json::from_value(
        json!({"id":id,"name":id,"agentType":agent,"command":command,
        "launchMode":mode,"managedConfig":config,"createdAt":Utc::now(),"updatedAt":Utc::now()}),
    )
    .unwrap()
}

/// Two projects and two profiles, of which one of each is chosen.
async fn fixture() -> (tempfile::TempDir, PeerAccess) {
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    for id in ["shared", "private"] {
        let project = Project {
            id: id.into(),
            name: format!("Project {id}"),
            repo_path: format!("C:/secret/{id}"),
            created_at: Utc::now(),
            updated_at: Utc::now(),
            kind: ProjectKind::Folder,
        };
        store.upsert_project(project).await.unwrap();
        let safe = json!({"permissionMode":"plan"});
        let safe = profile(id, "claude", "managed", safe, "claude --secret-option");
        store.upsert_agent_profile(safe, None).await.unwrap();
    }
    let settings = PeerAccessSettings {
        enabled: true,
        project_ids: set(["shared"]),
        profiles: BTreeMap::from([("shared".into(), set([]))]),
        all_projects: false,
        all_agents: false,
        ..Default::default()
    };
    store.set_peer_access_settings(&settings).await.unwrap();
    (dir, PeerAccess::new(store))
}
async fn ask(access: &PeerAccess, peer: &PeerIdentity, kind: &str, payload: Value) -> Value {
    let text = json!({"id":7,"type":kind,"payload":payload}).to_string();
    let answer = access
        .handle(peer, OWN, text.as_bytes(), None)
        .await
        .unwrap();
    assert_eq!(answer.reply["id"], 7);
    answer.reply
}
fn code_of(reply: &Value) -> &str {
    assert_eq!(reply["ok"], false, "{reply}");
    reply["error"]["code"].as_str().unwrap()
}

#[test]
fn both_computers_show_one_number_and_a_key_in_between_changes_it() {
    let now = Instant::now();
    let laptop = peer("laptop", "laptop-key");
    let show = |seen_by_studio: &PeerIdentity, seen_by_laptop: &str| {
        let mut incoming = Incoming::default();
        let mine = random();
        let (id, theirs) = incoming
            .start(seen_by_studio, "Laptop", &commitment(&mine), now)
            .unwrap();
        assert_eq!(incoming.question(now), None, "nothing to show yet");
        incoming
            .reveal(seen_by_studio, OWN, &id, &encode(mine), now)
            .unwrap();
        let theirs = decode_fixed(&theirs).unwrap();
        let asking = ("laptop", "laptop-key");
        let here = code(
            "account",
            asking,
            ("studio", seen_by_laptop),
            &mine,
            &theirs,
        );
        (here, incoming.question(now).unwrap().code)
    };
    let (here, there) = show(&laptop, "studio-key");
    assert_eq!((here.len(), &here), (6, &there));
    let (here, there) = show(&peer("laptop", "key-of-the-server"), "studio-key");
    assert_ne!(here, there);
    let (here, there) = show(&laptop, "key-of-the-server");
    assert_ne!(here, there);
}

#[test]
fn a_question_is_answered_once_and_only_as_it_was_shown() {
    let now = Instant::now();
    let laptop = peer("laptop", "k");
    let mut incoming = Incoming::default();
    let begin = |incoming: &mut Incoming, now| {
        let mine = random();
        let (id, _) = incoming
            .start(&laptop, "Laptop", &commitment(&mine), now)
            .unwrap();
        (id, mine)
    };
    // Another random part than the promised one.
    let (id, _) = begin(&mut incoming, now);
    let other = encode(random());
    assert_eq!(
        incoming.reveal(&laptop, OWN, &id, &other, now),
        Err("invalid_request")
    );

    let (old, mine) = begin(&mut incoming, now);
    incoming
        .reveal(&laptop, OWN, &old, &encode(mine), now)
        .unwrap();
    let shown = incoming.question(now).unwrap();
    assert_eq!(
        incoming.start(&peer("tablet", "t"), "Tablet", &commitment(&mine), now),
        Err("pairing_busy")
    );
    // A new try replaces the question, so an answer to the old one is void.
    let (id, mine) = begin(&mut incoming, now);
    assert_eq!(
        incoming.reveal(&peer("tablet", "t"), OWN, &id, &encode(mine), now),
        Err("pairing_expired")
    );
    incoming
        .reveal(&laptop, OWN, &id, &encode(mine), now)
        .unwrap();
    assert_eq!(incoming.answer(&old, &shown.code, true, now), None);
    let shown = incoming.question(now).unwrap();
    assert_eq!(incoming.answer(&id, "wrong!", true, now), None);
    let late = now + Duration::from_secs(301);
    assert!(incoming.answer(&id, &shown.code, true, now).is_some());
    assert_eq!(incoming.answer(&id, &shown.code, true, now), None);

    let (id, mine) = begin(&mut incoming, now);
    incoming
        .reveal(&laptop, OWN, &id, &encode(mine), now)
        .unwrap();
    let shown = incoming.question(now).unwrap();
    assert_eq!(incoming.answer(&id, &shown.code, true, late), None);
}

#[test]
fn a_refused_computer_waits_and_tries_are_few() {
    let now = Instant::now();
    let later = now + Duration::from_secs(601);
    let mut incoming = Incoming::default();
    let laptop = peer("laptop", "k");
    let mine = random();
    let try_it = |incoming: &mut Incoming, who: &PeerIdentity, now| {
        incoming.start(who, "Laptop", &commitment(&mine), now)
    };
    let (id, _) = try_it(&mut incoming, &laptop, now).unwrap();
    incoming
        .reveal(&laptop, OWN, &id, &encode(mine), now)
        .unwrap();
    let shown = incoming.question(now).unwrap().code;
    assert!(incoming.answer(&id, &shown, false, now).is_some());
    assert_eq!(try_it(&mut incoming, &laptop, now), Err("pairing_refused"));
    for _ in 0..5 {
        try_it(&mut incoming, &laptop, later).unwrap();
    }
    assert_eq!(try_it(&mut incoming, &laptop, later), Err("too_many_tries"));
}

#[tokio::test]
async fn a_computer_gets_the_chosen_names_after_the_approval_and_nothing_else() {
    let (_dir, access) = fixture().await;
    let laptop = peer("laptop", "k1");
    let hello = json!({"version":1,"name":"Lap\u{202e}top\n"});
    let reply = ask(&access, &laptop, "peer.hello", hello.clone()).await;
    assert_eq!(
        reply["payload"],
        json!({"version":1,"state":"new","name":crate::mobile_access::host_name(),
            "features":["peerFilesV1","peerLeadWorkV1","peerModelChoiceV1","peerResultsV1"]})
    );
    let reply = ask(&access, &laptop, "peer.catalog", json!({})).await;
    assert_eq!(code_of(&reply), "not_approved");

    let store = access.store.clone();
    store
        .approve_peer_source("account", "laptop", "Laptop", "k1")
        .await
        .unwrap();
    let reply = ask(&access, &laptop, "peer.catalog", json!({})).await;
    let catalog = reply["payload"].clone();
    assert_eq!(
        catalog["projects"],
        json!([{"id":"shared","name":"Project shared","worktrees":[]}])
    );
    assert_eq!(
        catalog["profiles"],
        json!([{"id":"shared","name":"shared","agentType":"claude"}])
    );
    assert!(!catalog.to_string().contains("secret"));

    // Requests of apps and phones, and fields that nobody defined.
    for kind in [
        "terminal.write",
        "hello",
        "mobile.hello",
        "peerAccess.update",
    ] {
        assert_eq!(
            code_of(&ask(&access, &laptop, kind, json!({})).await),
            "unknown_request"
        );
    }
    let more = json!({"paths":true});
    assert_eq!(
        code_of(&ask(&access, &laptop, "peer.catalog", more).await),
        "invalid_request"
    );
    let odd = br#"{"id":1,"type":"peer.catalog","payload":{},"as":"studio"}"#;
    assert!(access.handle(&laptop, OWN, odd, None).await.is_err());

    // The limit of one source only takes away.
    let limit = set(["private"]);
    store
        .limit_peer_source("account", "laptop", Some(&limit), Some(&limit))
        .await
        .unwrap();
    let catalog = ask(&access, &laptop, "peer.catalog", json!({})).await["payload"].clone();
    assert_eq!(
        (&catalog["projects"], &catalog["profiles"]),
        (&json!([]), &json!([]))
    );

    let names = store.peer_audit(50).await.unwrap();
    assert!(names
        .iter()
        .any(|r| r.entry.action == "peer.hello" && r.entry.name == "Laptop"));
    assert!(names
        .iter()
        .any(|r| r.entry.action == "unknown" && r.entry.outcome == "refused"));
    assert!(!format!("{names:?}").contains("terminal.write"));
}

#[tokio::test]
async fn every_request_reads_the_permission_again() {
    let (_dir, access) = fixture().await;
    let store = access.store.clone();
    let laptop = peer("laptop", "k1");
    for kind in ["peer.dispatch", "peer.events", "peer.stop", "peer.file"] {
        assert_eq!(
            code_of(&ask(&access, &laptop, kind, json!({})).await),
            "not_approved"
        );
    }
    let allowed = || async { ask(&access, &laptop, "peer.catalog", json!({})).await };
    store
        .approve_peer_source("account", "laptop", "Laptop", "k1")
        .await
        .unwrap();
    assert_eq!(allowed().await["ok"], true);

    // The same ID with another key, as after a new sign-in or a stolen name.
    let other = ask(&access, &peer("laptop", "k2"), "peer.catalog", json!({})).await;
    assert_eq!(code_of(&other), "not_approved");
    assert_eq!(code_of(&allowed().await), "not_approved");
    store
        .approve_peer_source("account", "laptop", "Laptop", "k1")
        .await
        .unwrap();
    let mut elsewhere = laptop.clone();
    elsewhere.account_id = "other".into();
    let reply = ask(&access, &elsewhere, "peer.catalog", json!({})).await;
    assert_eq!(code_of(&reply), "not_approved");

    let mut settings = store.peer_access_settings().await.unwrap();
    settings.enabled = false;
    store.set_peer_access_settings(&settings).await.unwrap();
    assert_eq!(code_of(&allowed().await), "not_accepting");
    settings.enabled = true;
    store.set_peer_access_settings(&settings).await.unwrap();
    store.revoke_peer_source("account", "laptop").await.unwrap();
    assert_eq!(code_of(&allowed().await), "revoked");
    let start = json!({"name":"Laptop","commitment":commitment(&random())});
    assert_eq!(
        code_of(&ask(&access, &laptop, "peer.pair.start", start).await),
        "revoked"
    );
    // Settings that cannot be read close the door.
    store
        .set_metadata("peerAccess.settings", "{")
        .await
        .unwrap();
    assert_eq!(code_of(&allowed().await), "not_accepting");
}

#[test]
fn a_profile_that_asks_for_less_needs_its_own_consent() {
    let managed = |agent: &str, config: Value| profile("p", agent, "managed", config, "x");
    let safe = managed("claude", json!({"permissionMode":"plan"}));
    assert_eq!(profile_risks(&safe), set([]));
    let bypass = managed("claude", json!({"permissionMode":"bypassPermissions"}));
    assert_eq!(profile_risks(&bypass), set(["bypassPermissions"]));
    for (agent, key, mode, risk) in [
        ("claude", "permissionMode", "auto", "smartApprove"),
        ("claude", "permissionMode", "acceptEdits", "acceptEdits"),
        ("grok", "permissionMode", "auto", "smartApprove"),
        ("cursor", "permissionMode", "autoReview", "smartApprove"),
        ("devin", "permissionMode", "accept-edits", "acceptEdits"),
        ("vibe", "approvalPolicy", "accept-edits", "acceptEdits"),
        ("agy", "mode", "accept-edits", "acceptEdits"),
    ] {
        let profile = managed(agent, json!({key: mode}));
        assert_eq!(profile_risks(&profile), set([risk]), "{agent} {mode}");
    }
    let asks = managed("devin", json!({"permissionMode":"auto"}));
    assert_eq!(profile_risks(&asks), set([]));
    for agent in ["amp", "fx", "pi"] {
        assert_eq!(
            profile_risks(&managed(agent, json!({}))),
            set(["noKnownApprovals"])
        );
    }
    assert_eq!(
        profile_risks(&managed("someone", json!({}))),
        set(["unknownAgent"])
    );
    let command = |line: &str| profile("p", "codex", "command", Value::Null, line);

    let agree = |risks: BTreeSet<String>| PeerAccessSettings {
        profiles: BTreeMap::from([("p".into(), risks)]),
        ..Default::default()
    };
    assert!(profile_allowed(&agree(set([])), &safe));
    // The profile was changed after the user had chosen it.
    assert!(!profile_allowed(&agree(set([])), &bypass));
    assert!(profile_allowed(&agree(profile_risks(&bypass)), &bypass));
    let agreed = agree(profile_risks(&command("codex")));
    assert!(profile_allowed(&agreed, &command("codex")));
    assert!(!profile_allowed(&agreed, &command("codex --yolo")));
    // All Agents is the start, and one that acts without asking is left out.
    assert!(profile_allowed(&PeerAccessSettings::default(), &safe));
    assert!(!profile_allowed(&PeerAccessSettings::default(), &bypass));
}

#[test]
fn names_of_another_computer_cannot_hide_text() {
    let catalog = |id: &str, name: &str| -> Catalog {
        serde_json::from_value(json!({
            "projects":[{"id":id,"name":name,"worktrees":[{"id":"w","name":name}]}],
            "profiles":[{"id":"p","name":name,"agentType":"codex"}],
            "maxConcurrent":2,"dailyLimit":20,
        }))
        .unwrap()
    };
    let shown = catalog("one", " web\u{202e}site\u{200b}\n ")
        .cleaned_from_other()
        .unwrap();
    assert_eq!(shown, catalog("one", "website"));
    let other = "\u{7db2}\u{7ad9} & Co.";
    assert_eq!(
        catalog("one", other).cleaned_from_other(),
        Some(catalog("one", other))
    );
    assert_eq!(catalog("one\u{202e}", "website").cleaned_from_other(), None);
    assert_eq!(catalog("one", &"x".repeat(257)).cleaned_from_other(), None);
}

#[tokio::test]
async fn a_list_that_leaves_projects_out_says_so() {
    let (_dir, access) = fixture().await;
    let store = access.store.clone();
    let mut settings = store.peer_access_settings().await.unwrap();
    for number in 0..500 {
        let id = format!("many{number:03}");
        let project = Project {
            id: id.clone(),
            name: id.clone(),
            repo_path: format!("C:/many/{id}"),
            created_at: Utc::now(),
            updated_at: Utc::now(),
            kind: ProjectKind::Folder,
        };
        store.upsert_project(project).await.unwrap();
        settings.project_ids.insert(id);
    }
    store.set_peer_access_settings(&settings).await.unwrap();
    store
        .approve_peer_source("account", "laptop", "Laptop", "k1")
        .await
        .unwrap();
    let laptop = peer("laptop", "k1");
    let list = ask(&access, &laptop, "peer.catalog", json!({})).await["payload"].clone();
    assert_eq!(list["projects"].as_array().unwrap().len(), 500);
    assert_eq!(list["moreProjects"], true);

    // With no more than fit, nothing is said.
    settings.project_ids.remove("shared");
    store.set_peer_access_settings(&settings).await.unwrap();
    let list = ask(&access, &laptop, "peer.catalog", json!({})).await["payload"].clone();
    assert_eq!(list["projects"].as_array().unwrap().len(), 500);
    assert_eq!(list["moreProjects"], Value::Null);
}
