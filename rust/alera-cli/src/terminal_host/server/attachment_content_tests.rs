#![cfg(test)]

use super::bot_worker_dispatch_tests::Fixture;
use super::room_attachments_tests::upload;
use super::room_delivery_tests::{
    add_phone, answer, call, from_phone, let_phone, page, post, room,
};
use alera_core::runtime::{ManagementMobileAccess, ManagementStoredEvent};
use base64::Engine as _;
use serde_json::{json, Value};

const DESKTOP: u64 = 1;
const PHONE: u64 = 3;

pub(super) async fn read(fixture: &Fixture, client: u64, payload: Value) -> Result<Value, String> {
    let prefix = if client == PHONE {
        "mobile.management"
    } else {
        "managementAgent"
    };
    let method = format!("{prefix}.attachmentContent");
    let part = fixture
        .actor
        .attachment_part(client, &method, &payload)
        .await;
    let part = part.map_err(|error| error.to_string())?;
    part.await.map_err(|error| error.to_string())
}

fn bytes(part: &Value) -> Vec<u8> {
    let data = part["data"].as_str().unwrap();
    base64::engine::general_purpose::STANDARD
        .decode(data)
        .unwrap()
}

fn of(message: &Value, file: usize) -> Value {
    json!({"messageId":message["id"],"ref":message["attachments"][file]["ref"]})
}

async fn note(fixture: &mut Fixture, files: Value) -> Value {
    let more = json!({"note":true,"attachments":files});
    post(fixture, "Look", more).await.unwrap()
}

#[tokio::test]
async fn a_phone_reads_an_upload_and_a_file_of_the_computer_without_its_place() {
    let mut fixture = room().await;
    add_phone(&mut fixture).await;
    let path = fixture.dir.path().join("notes.txt");
    std::fs::write(&path, "hello").unwrap();
    let id = upload(&fixture, "shot.png");
    let sent = note(&mut fixture, json!([{"path":path},{"id":id}])).await;
    for access in [
        ManagementMobileAccess::ReadOnly,
        ManagementMobileAccess::Review,
    ] {
        let_phone(&fixture, access).await;
        let seen = from_phone(&mut fixture, "roomMessages", json!({}))
            .await
            .unwrap();
        assert!(!seen.to_string().contains("\"path\""), "{seen}");
        let seen = &seen["messages"][0];
        assert_eq!(seen["attachments"][0]["ref"], sent["attachments"][0]["ref"]);
        for (file, name, content) in [(0, "notes.txt", "hello"), (1, "shot.png", "a")] {
            let part = read(&fixture, PHONE, of(seen, file)).await.unwrap();
            assert_eq!(bytes(&part), content.as_bytes());
            let size = content.len();
            let data = part["data"].clone();
            assert_eq!(
                part,
                json!({"name":name,"size":size,"offset":0,"data":data,"next":null})
            );
            assert_eq!(read(&fixture, DESKTOP, of(seen, file)).await.unwrap(), part);
        }
    }
    let_phone(&fixture, ManagementMobileAccess::Disabled).await;
    assert!(read(&fixture, PHONE, of(&sent, 0)).await.is_err());
    // The command line of an Agent is no app.
    assert!(read(&fixture, 2, of(&sent, 0)).await.is_err());
}

#[tokio::test]
async fn only_files_of_the_named_message_can_be_read() {
    let mut fixture = room().await;
    let path = fixture.dir.path().join("notes.txt");
    std::fs::write(&path, "hello").unwrap();
    let files = json!([{"path":path}]);
    let first = note(&mut fixture, files.clone()).await;
    let second = note(&mut fixture, files).await;
    // It stays the same, but not in another message.
    let shown = page(&mut fixture).await;
    let own = &first["attachments"][0]["ref"];
    assert_eq!(&shown["messages"][0]["attachments"][0]["ref"], own);
    assert_ne!(&second["attachments"][0]["ref"], own);
    for (message, reference) in [
        (&second["id"], own.clone()),
        (&first["id"], json!("0".repeat(32))),
        (&first["id"], json!(path)),
        (&json!(uuid::Uuid::new_v4().to_string()), own.clone()),
    ] {
        let wrong = json!({"messageId":message,"ref":reference});
        let error = read(&fixture, DESKTOP, wrong).await.unwrap_err();
        assert!(error.contains("does not belong"), "{error}");
    }
    let both = json!({"messageId":first["id"],"managementSessionId":fixture.chat,"ref":own});
    let place = json!({"messageId":first["id"],"ref":own,"path":path});
    for wrong in [json!({"ref":own}), both, place] {
        assert!(read(&fixture, DESKTOP, wrong).await.is_err());
    }
}

#[tokio::test]
async fn a_large_file_comes_in_parts_and_must_not_change_between_them() {
    let mut fixture = room().await;
    let path = fixture.dir.path().join("long.bin");
    let content: Vec<u8> = (0..1_200_000u32).map(|n| (n % 251) as u8).collect();
    std::fs::write(&path, &content).unwrap();
    let sent = note(&mut fixture, json!([{"path":path}])).await;
    let at = |offset: &Value| {
        let mut request = of(&sent, 0);
        request["offset"] = offset.clone();
        request
    };
    let (mut all, mut offset, mut parts) = (Vec::new(), json!(0), 0);
    while !offset.is_null() {
        let part = read(&fixture, DESKTOP, at(&offset)).await.unwrap();
        assert_eq!(
            (&part["offset"], &part["size"]),
            (&offset, &json!(content.len()))
        );
        // The relay closes a connection above this size.
        assert!(part.to_string().len() < 1024 * 1024 - 1024);
        all.extend(bytes(&part));
        offset = part["next"].clone();
        parts += 1;
    }
    assert!(all == content && parts == 3);

    let next = read(&fixture, DESKTOP, at(&json!(0))).await.unwrap()["next"].clone();
    std::fs::write(&path, &content[..1_000_000]).unwrap();
    for offset in [next, json!(1_100_000)] {
        let error = read(&fixture, DESKTOP, at(&offset)).await.unwrap_err();
        assert!(error.contains("changed while"), "{error}");
    }
    assert!(read(&fixture, DESKTOP, at(&json!(0))).await.is_ok());
    std::fs::write(&path, "").unwrap();
    let empty = read(&fixture, DESKTOP, at(&json!(0))).await.unwrap();
    assert_eq!((&empty["data"], &empty["next"]), (&json!(""), &Value::Null));
}

#[tokio::test]
async fn what_is_no_readable_file_is_said_plainly() {
    let mut fixture = room().await;
    let place = |name: &str| fixture.dir.path().join(name);
    let (folder, large, gone) = (place("folder"), place("large.bin"), place("gone.txt"));
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(&gone, "x").unwrap();
    let limit = 25 * 1024 * 1024;
    let sized = std::fs::File::create(&large).unwrap();
    sized.set_len(limit + 1).unwrap();
    let files = json!([{"path":folder},{"path":large},{"path":gone}]);
    let sent = note(&mut fixture, files).await;
    std::fs::remove_file(&gone).unwrap();
    for (file, words) in [
        (0, "folder"),
        (1, "larger than 25 MB"),
        (2, "no longer exists"),
    ] {
        let error = read(&fixture, DESKTOP, of(&sent, file)).await.unwrap_err();
        assert!(error.contains(words), "{error}");
        assert!(!error.contains(fixture.dir.path().to_str().unwrap()));
    }
    sized.set_len(limit).unwrap();
    assert!(read(&fixture, DESKTOP, of(&sent, 1)).await.is_ok());
}

#[tokio::test]
async fn a_file_of_a_single_chat_is_read_from_the_running_and_the_saved_conversation() {
    let mut fixture = room().await;
    add_phone(&mut fixture).await;
    let_phone(&fixture, ManagementMobileAccess::ReadOnly).await;
    let path = fixture.dir.path().join("notes.txt");
    std::fs::write(&path, "hello").unwrap();
    let (chat, generation) = (fixture.chat.clone(), fixture.generation.clone());
    let send = json!({"managementSessionId":chat,"generation":generation,"text":"Look",
        "attachments":[{"path":path}]});
    call(&mut fixture, "prompt", send).await.unwrap();
    let live = json!({"managementSessionId":chat,"generation":generation,"afterCursor":0});
    let live = from_phone(&mut fixture, "events", live).await.unwrap();
    let items = live["items"].as_array().unwrap();
    let event = items
        .iter()
        .find(|item| item["event"]["attachments"].is_array());
    let event = event.unwrap();
    let file = &event["event"]["attachments"][0];
    assert!(file.get("path").is_none());
    let ask = json!({"managementSessionId":chat,"ref":file["ref"]});
    let part = read(&fixture, PHONE, ask.clone()).await.unwrap();
    assert_eq!(bytes(&part), b"hello");

    let saved = json!({"kind":"userPrompt","turnId":"t","text":"Look",
        "attachments":[{"id":null,"name":"notes.txt","path":path,"image":false}]});
    let saved = ManagementStoredEvent {
        cursor: event["cursor"].as_i64().unwrap(),
        event: saved,
    };
    let store = fixture.actor.runtime_store.clone();
    store
        .append_management_history(&chat, &generation, &[saved])
        .await
        .unwrap();
    assert!(fixture
        .actor
        .management_agent
        .live_attachments("none")
        .is_empty());
    let history = json!({"managementSessionId":chat});
    let history = from_phone(&mut fixture, "sessionHistory", history)
        .await
        .unwrap();
    assert_eq!(&history["items"][0]["event"]["attachments"][0], file);
    fixture.actor.management_agent = Default::default();
    let part = read(&fixture, PHONE, ask.clone()).await.unwrap();
    assert_eq!(bytes(&part), b"hello");
    let other = json!({"managementSessionId":uuid::Uuid::new_v4().to_string(),"ref":ask["ref"]});
    assert!(read(&fixture, PHONE, other).await.is_err());
}

#[tokio::test]
async fn a_phone_reads_files_an_agent_names_but_none_the_user_names() {
    let mut fixture = room().await;
    add_phone(&mut fixture).await;
    let_phone(&fixture, ManagementMobileAccess::ReadOnly).await;
    // Outside of every folder of a project.
    let other = tempfile::Builder::new().prefix("shots").tempdir().unwrap();
    let shot = other.path().join("shot.png");
    std::fs::write(&shot, b"\x89PNG\r\n\x1a\n0000").unwrap();
    let notes = other.path().join("notes.txt");
    std::fs::write(&notes, "hello").unwrap();
    let words = format!("See {} and {}, not {}.gone", shot.display(), notes.display(), shot.display());
    let bot = json!({"target":{"kind":"bot","id":fixture.bot}});
    post(&mut fixture, &words, bot).await.unwrap();
    answer(&mut fixture, 1, Some("room"), &words).await;

    page(&mut fixture).await;
    fixture.actor.rooms.files.settle().await;
    let shown = page(&mut fixture).await;
    let all = shown["messages"].as_array().unwrap();
    let user_names: Vec<_> = all[0]["namedFiles"].as_array().unwrap().iter().collect();
    assert_eq!(user_names.len(), 2, "{}", all[0]);
    assert!(all[0].get("attachments").is_none());
    assert_eq!((&user_names[0]["name"], &user_names[0]["image"]), (&json!("shot.png"), &json!(true)));
    assert_eq!(user_names[1]["path"], json!(notes));

    // Agent report copies shot.png into attachments and deduplicates it from namedFiles.
    let answered = all.last().unwrap();
    assert_eq!(answered["attachments"].as_array().unwrap().len(), 1, "{answered}");
    assert_eq!((&answered["attachments"][0]["name"], &answered["attachments"][0]["image"]), (&json!("shot.png"), &json!(true)));
    let agent_names: Vec<_> = answered["namedFiles"].as_array().unwrap().iter().collect();
    assert_eq!(agent_names.len(), 1, "{answered}");
    assert_eq!(agent_names[0]["path"], json!(notes));

    let seen = from_phone(&mut fixture, "roomMessages", json!({})).await.unwrap();
    assert_eq!(seen["messages"][0]["namedFiles"], json!([]));
    assert!(seen["messages"][0].get("attachments").is_none());
    let told = seen["messages"].as_array().unwrap().last().unwrap();
    let files = told["attachments"].as_array().unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0]["name"], "shot.png");
    assert_eq!(files[0]["image"], true);
    assert!(files[0].get("path").is_none());
    assert_eq!(told["namedFiles"], json!([]));
    let request = |message: &Value, file: &Value| json!({"messageId":message["id"],"ref":file["ref"]});
    let part = read(&fixture, PHONE, request(told, &files[0])).await.unwrap();
    assert_eq!(bytes(&part)[1..4], *b"PNG");
    // Neither what the user wrote nor what was left out can be asked for.
    for (message, file) in [(&all[0], 0), (answered, 0)] {
        let request = request(message, &message["namedFiles"][file]);
        assert!(read(&fixture, PHONE, request).await.is_err());
    }
    // Overwriting the original does not break the copied report picture attachment.
    std::fs::write(&shot, "hello, not a picture").unwrap();
    let part = read(&fixture, PHONE, request(told, &files[0])).await.unwrap();
    assert_eq!(bytes(&part)[1..4], *b"PNG");
}
