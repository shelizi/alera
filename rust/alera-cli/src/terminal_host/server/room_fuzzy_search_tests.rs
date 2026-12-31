use super::super::bot_worker_tracking_tests::working;
use super::super::room_delivery_tests::{add_phone, call, let_phone, room};
use super::*;
use crate::terminal_host::client::ClientHandle;
use crate::terminal_host::server::ClientState;
use alera_core::runtime::{ManagementMobileAccess, NewRoomMessage};
use chrono::Utc;

fn find(query: &str, text: &str) -> Option<(u64, Vec<(usize, usize)>)> {
    Words::new(query).find(text)
}

async fn say(store: &RuntimeStore, text: &str) -> i64 {
    let message = NewRoomMessage {
        id: uuid::Uuid::new_v4().to_string(),
        project_id: Some("project".into()),
        text: text.into(),
        ..Default::default()
    };
    store.post_room_message(message, Utc::now()).await.unwrap();
    store.latest_room_sequence().await.unwrap()
}

/// Many at once, which none of them clears away.
async fn say_many(store: &RuntimeStore, count: i64, text: &str) {
    sqlx::query("INSERT INTO roomMessages(id,projectId,author,authorName,text,createdAt) WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<?) SELECT lower(hex(randomblob(16))),NULL,'user','You',?,'2026-01-01T00:00:00.000Z' FROM n")
        .bind(count)
        .bind(text)
        .execute(store.pool())
        .await
        .unwrap();
}

fn search(text: &str, limit: usize, next: Option<(i64, u64)>) -> FuzzySearch {
    FuzzySearch {
        search: RoomSearch {
            text: Some(text.into()),
            ..Default::default()
        },
        limit,
        snapshot: next.map(|(snapshot, _)| snapshot),
        offset: next.map(|(_, offset)| offset).unwrap_or_default(),
    }
}

const ENOUGH: Duration = Duration::from_secs(600);

/// All pages, as an app shows them: the best one first.
async fn all_pages(store: &RuntimeStore, text: &str, limit: usize, time: Duration) -> Vec<i64> {
    let mut shown = Vec::new();
    let mut next = None;
    for _ in 0..1_000 {
        let page = search(text, limit, next).look(store.clone(), time);
        let page = page.await.unwrap();
        assert!(page.messages.len() <= limit);
        shown.extend(page.messages.iter().rev().map(|message| message.sequence));
        next = page.next;
        if next.is_none() {
            assert!(!page.unfinished);
            return shown;
        }
    }
    panic!("the search never ends");
}

#[test]
fn typos_words_apart_and_cjk_are_found() {
    assert_eq!(find("relase", "A release is ready").unwrap().0, 2);
    let (_, ranges) = find("login works", "It now works, then login is fixed").unwrap();
    assert_eq!(ranges, [(7, 12), (19, 24)]);
    assert_eq!(find("登入", "登录已可用").unwrap().0, 2);
    assert_eq!(find("login", "Nothing of the kind"), None);
    assert_eq!(find("ab", "a b"), None);
}

#[test]
fn matches_deep_in_a_long_message_are_marked() {
    let text = format!("{} release", "x".repeat(1_201));
    assert_eq!(find("RELEASE", &text), Some((0, vec![(1_202, 1_209)])));
    assert_eq!(find("relase", &text), Some((2, vec![(1_202, 1_209)])));
    // Some letters become two when they are written small.
    assert_eq!(find("release", "İİ Release"), Some((0, vec![(3, 10)])));
}

/// The cheap check may only pass over what does not match anyway.
#[test]
fn the_cheap_check_loses_no_match() {
    let word = "release";
    let letters: Vec<char> = word.chars().collect();
    let mut typos = Vec::new();
    for at in 0..letters.len() {
        let mut gone = letters.clone();
        gone.remove(at);
        let mut other = letters.clone();
        other[at] = 'x';
        let mut more = letters.clone();
        more.insert(at, 'x');
        typos.extend([gone, other, more]);
    }
    for first in typos.clone() {
        for at in 0..first.len() {
            let mut second = first.clone();
            second[at] = 'y';
            typos.push(second);
        }
    }
    let wanted = Words::new(word);
    for typo in typos {
        let typo: String = typo.into_iter().collect();
        let found = wanted.find(&format!("- {typo} -"));
        assert!(found.is_some(), "{typo}");
    }
}

#[tokio::test]
async fn every_message_is_compared_and_shown_once() {
    let fixture = working("codex").await;
    let store = &fixture.actor.runtime_store;
    let exact = say(store, "The zeppelin landed").await;
    let typo = say(store, "The zepelin landed").await;
    say_many(store, 3 * BATCH + 7, "Something else").await;
    let newer = say(store, "A zeppelin again").await;
    say_many(store, BATCH, "Something else").await;
    for limit in [1, 2, 50] {
        let shown = all_pages(store, "zeppelin", limit, ENOUGH).await;
        assert_eq!(shown, [newer, exact, typo], "{limit}");
    }
}

#[tokio::test]
async fn more_exact_matches_than_one_page_are_all_shown() {
    let fixture = working("codex").await;
    let store = &fixture.actor.runtime_store;
    say_many(store, 2_300, "zeppelin").await;
    let shown = all_pages(store, "zeppelin", 200, ENOUGH).await;
    assert_eq!(shown.len(), 2_300);
    assert!(shown.windows(2).all(|pair| pair[0] > pair[1]));
}

#[tokio::test]
async fn messages_that_come_or_go_do_not_move_the_next_page() {
    let fixture = working("codex").await;
    let store = &fixture.actor.runtime_store;
    let mut said = Vec::new();
    for _ in 0..4 {
        said.push(say(store, "zeppelin").await);
    }
    let first = search("zeppelin", 2, None).look(store.clone(), ENOUGH);
    let first = first.await.unwrap();
    let shown: Vec<i64> = first.messages.iter().map(|item| item.sequence).collect();
    assert_eq!(shown, [said[2], said[3]]);
    say(store, "zeppelin").await;
    sqlx::query("DELETE FROM roomMessages WHERE sequence=?")
        .bind(said[3])
        .execute(store.pool())
        .await
        .unwrap();
    let rest = search("zeppelin", 2, first.next).look(store.clone(), ENOUGH);
    let rest = rest.await.unwrap();
    let shown: Vec<i64> = rest.messages.iter().map(|item| item.sequence).collect();
    assert_eq!(shown, [said[0], said[1]]);
    assert_eq!(rest.next, None);
}

/// Without any time each page compares one message, and the search still
/// reaches the first one.
#[tokio::test]
async fn a_search_that_took_too_long_goes_on_where_it_stopped() {
    let fixture = working("codex").await;
    let store = &fixture.actor.runtime_store;
    let old = say(store, "zepelin").await;
    say_many(store, 20, "Something else").await;
    let new = say(store, "zeppelin").await;
    say_many(store, 5, "Something else").await;

    let first = search("zeppelin", 50, None).look(store.clone(), Duration::ZERO);
    let first = first.await.unwrap();
    assert!(first.messages.is_empty() && first.unfinished && first.next.is_some());
    let shown = all_pages(store, "zeppelin", 50, Duration::ZERO).await;
    assert_eq!(shown, [new, old]);
    // An app may go on in time after all.
    let rest = search("zeppelin", 50, first.next).look(store.clone(), ENOUGH);
    let rest = rest.await.unwrap();
    assert_eq!(rest.messages.len(), 2);
    assert!(!rest.unfinished && rest.next.is_none());
}

#[test]
fn the_place_of_the_last_result_stays_exact_in_a_browser() {
    let worst = Hit {
        // As many typos as 200 characters allow.
        rank: 201,
        sequence: 1,
    };
    assert!(worst.place(1 << 39) < 1 << 53);
    let exact = Hit {
        rank: 0,
        sequence: 1,
    };
    let typo = Hit {
        rank: 1,
        sequence: 1 << 39,
    };
    assert!(exact.place(1 << 39) < typo.place(1 << 39));
}

#[tokio::test]
async fn the_host_goes_on_while_a_search_runs() {
    let mut fixture = room().await;
    say(&fixture.actor.runtime_store, "The zeppelin landed").await;
    add_phone(&mut fixture).await;
    let_phone(&fixture, ManagementMobileAccess::ReadOnly).await;
    let (inbox, mut commands) = tokio::sync::mpsc::unbounded_channel();
    fixture.actor.inbox = inbox;
    let (app, mut answers) = ClientHandle::test_channels();
    let app = ClientState::local(app, true);
    fixture.actor.clients.insert(71, app);
    let ask = json!({"text":"zepelin","fuzzy":true});
    let method = "managementAgent.searchRoomMessages";
    let actor = &mut fixture.actor;
    let begun = actor.try_start_deferred_request(71, 5, method, &ask).await;
    assert!(begun.unwrap());
    // Exact words are answered at once.
    let exact = json!({"text":"zeppelin"});
    let begun = actor
        .try_start_deferred_request(71, 6, method, &exact)
        .await;
    assert!(!begun.unwrap());
    let found = tokio::time::timeout(Duration::from_secs(20), commands.recv());
    let found = found.await.unwrap().unwrap();
    assert!(matches!(
        found,
        ServerCommand::RoomMessagesFound {
            for_phone: false,
            ..
        }
    ));
    actor.handle(found).await;
    let answer = answers.recv().await.unwrap().as_json().unwrap();
    assert_eq!((&answer["id"], &answer["ok"]), (&json!(5), &json!(true)));
    let page = &answer["payload"];
    assert_eq!(page["messages"][0]["text"], "The zeppelin landed");
    assert_eq!(page["searchLimited"], false);

    let phone = "mobile.management.searchRoomMessages";
    let begun = actor.try_start_deferred_request(3, 7, phone, &ask).await;
    assert!(begun.unwrap());
    let_phone(&fixture, ManagementMobileAccess::Disabled).await;
    let actor = &mut fixture.actor;
    let begun = actor.try_start_deferred_request(3, 8, phone, &ask).await;
    assert!(begun.is_err());
}

#[tokio::test]
async fn a_page_begins_with_its_weakest_match() {
    let mut fixture = room().await;
    let store = fixture.actor.runtime_store.clone();
    say(&store, "zeppelin").await;
    say(&store, "zepelin").await;
    let ask = json!({"text":"zeppelin","fuzzy":true});
    let found = call(&mut fixture, "searchRoomMessages", ask).await.unwrap();
    let texts: Vec<_> = found["messages"].as_array().unwrap().iter().collect();
    // Apps show the last one at the top.
    assert_eq!(texts[0]["text"], "zepelin");
    assert_eq!(texts[1]["text"], "zeppelin");
}
