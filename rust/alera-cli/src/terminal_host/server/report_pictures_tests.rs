use super::super::report_pictures::{
    copy_report_images, extract_report_images, list_picture_dirs, matches_image_magic,
    open_verified_image, remove_orphan_picture_dirs, CopyLimits, REPORT_PICTURES_DIR,
};
use super::super::room_attachments::hide_message_paths;
use super::super::room_delivery_tests::{page, room};
use alera_core::runtime::{NewRoomMessage, RoomAuthor, RoomChat};
use chrono::Utc;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use url::Url;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR";
const JPG: &[u8] = b"\xff\xd8\xff\xe0\x00\x10JFIF\x00\x01";
const GIF: &[u8] = b"GIF89a\x01\x00\x01\x00\x00\x00";
const WEBP: &[u8] = b"RIFF\x10\x00\x00\x00WEBP";
const BMP: &[u8] = b"BM\x36\x00\x00\x00\x00\x00\x00\x00\x36\x00";

fn write_file(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, bytes).unwrap();
}

fn plain_tempdir(prefix: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(prefix).tempdir().unwrap()
}

#[test]
fn extracts_markdown_file_urls_and_slash_variants_while_rejecting_network_paths() {
    let dir = plain_tempdir("pics");
    let root = dunce::canonicalize(dir.path()).unwrap();
    let spaced = root.join("shot one.png");
    let cjk = root.join("截圖.png");
    let md_plain = root.join("md_plain.jpg");
    let md_angle = root.join("md angle.webp");
    let slash_back = root.join("back.gif");
    let slash_fwd = root.join("fwd.bmp");
    for path in [&spaced, &cjk, &md_plain, &md_angle, &slash_back, &slash_fwd] {
        write_file(path, PNG);
    }
    let spaced_url = Url::from_file_path(&spaced).unwrap().to_string();
    let cjk_url = Url::from_file_path(&cjk).unwrap().to_string();
    let md_plain_s = md_plain.to_string_lossy().replace('\\', "/");
    let md_angle_s = md_angle.to_string_lossy().replace('\\', "/");
    // Backslashes on Windows. Elsewhere they are no separators.
    let back_s = slash_back.to_string_lossy();
    let fwd_s = slash_fwd.to_string_lossy().replace('\\', "/");

    let text = format!(
        "See {spaced_url} and 截圖：{cjk_url}。\n\
         ![plain]({md_plain_s} \"title\")\n\
         ![angle](<{md_angle_s}>)\n\
         back: `{back_s}` fwd: {fwd_s}\n\
         ignore \\\\server\\share\\net.png //server/share/net.png \
         file://server/share/net.png https://example.com/a.png \
         \\\\?\\C:\\device.png ../escape.png C:\\not-an-image.txt C:\\shortcut.lnk"
    );
    let found = extract_report_images(&text, None);
    let names: Vec<String> = found
        .iter()
        .filter_map(|item| item.path.file_name()?.to_str().map(str::to_owned))
        .collect();
    assert_eq!(names.len(), 6, "found: {names:?}");
    for expected in [
        "shot one.png",
        "截圖.png",
        "md_plain.jpg",
        "md angle.webp",
        "back.gif",
        "fwd.bmp",
    ] {
        assert!(
            names.iter().any(|name| name == expected),
            "{expected} missing in {names:?}"
        );
    }
}

#[test]
fn handles_chinese_paths_without_panicking() {
    let workspace = plain_tempdir("ws");
    let ws_root = dunce::canonicalize(workspace.path()).unwrap();
    let rel_img = ws_root.join("測試圖").join("a.png");
    write_file(&rel_img, PNG);

    // Must not panic when byte index 7 falls inside a multi-byte UTF-8 character.
    for sample in [
        "測試圖/a.png",
        "![中文](測試圖/a.png)",
        "D:/圖片/a.png",
        "![中文](D:/圖片/a.png)",
        "D:\\圖片\\a.png",
        "![url](file:///D:/圖片/a.png)",
        "file://圖/a.png",
        "圖片不足七",
    ] {
        let _ = extract_report_images(sample, Some(&ws_root));
    }

    let found_rel = extract_report_images("測試圖/a.png", Some(&ws_root));
    assert_eq!(found_rel.len(), 1, "{found_rel:?}");
    assert_eq!(found_rel[0].path, rel_img);

    let found_md_rel = extract_report_images("![截圖](測試圖/a.png)", Some(&ws_root));
    assert_eq!(found_md_rel.len(), 1, "{found_md_rel:?}");
    assert_eq!(found_md_rel[0].path, rel_img);

    // Without a space, the words before an absolute path belong to no name.
    let runtime = plain_tempdir("runtime");
    let after_words = format!("截圖在{}", rel_img.display());
    let found = extract_report_images(&after_words, Some(&ws_root));
    assert_eq!(found.len(), 1, "{found:?}");
    let copied = copy_report_images(
        runtime.path(),
        &uuid::Uuid::new_v4().to_string(),
        found,
        0,
        HashSet::new(),
        CopyLimits::default(),
    );
    assert_eq!(copied.len(), 1, "{copied:?}");
    assert_eq!(copied[0].0.name, "a.png");

    let found_abs = extract_report_images("D:/圖片/a.png", None);
    assert_eq!(found_abs.len(), 1, "{found_abs:?}");
    assert!(found_abs[0].path.ends_with("a.png"));

    let found_md_abs = extract_report_images("![截圖](D:/圖片/a.png)", None);
    assert_eq!(found_md_abs.len(), 1, "{found_md_abs:?}");
    assert!(found_md_abs[0].path.ends_with("a.png"));
}

#[test]
fn validates_image_magic_bytes_and_rejects_mismatched_or_secret_files() {
    assert!(matches_image_magic("png", PNG));
    assert!(matches_image_magic("jpg", JPG));
    assert!(matches_image_magic("jpeg", JPG));
    assert!(matches_image_magic("gif", GIF));
    assert!(matches_image_magic("webp", WEBP));
    assert!(matches_image_magic("bmp", BMP));
    assert!(!matches_image_magic("png", JPG));
    assert!(!matches_image_magic("svg", b"<svg></svg>"));

    let dir = plain_tempdir("pics");
    let root = dunce::canonicalize(dir.path()).unwrap();
    let real_png = root.join("real.png");
    let fake_png = root.join("fake.png");
    let mismatch = root.join("wrong.jpg");
    let secret = root.join("secret.png");
    let hidden = root.join(".ssh").join("shot.png");
    write_file(&real_png, PNG);
    write_file(&fake_png, b"not actually a png file");
    write_file(&mismatch, PNG);
    write_file(&secret, PNG);
    write_file(&hidden, PNG);

    assert!(open_verified_image(&real_png, 1024).is_some());
    assert!(open_verified_image(&fake_png, 1024).is_none());
    assert!(open_verified_image(&mismatch, 1024).is_none());
    assert!(open_verified_image(&secret, 1024).is_none());
    assert!(open_verified_image(&hidden, 1024).is_none());
    assert!(open_verified_image(&root.join("AppData/Local/Mail/shot.png"), 1024).is_none());
}

#[test]
fn rejects_symlinks_and_junctions() {
    let outside = plain_tempdir("outside");
    let outside_root = dunce::canonicalize(outside.path()).unwrap();
    let real_img = outside_root.join("target.png");
    write_file(&real_img, PNG);

    let holder = plain_tempdir("holder");
    let holder_root = dunce::canonicalize(holder.path()).unwrap();

    #[cfg(windows)]
    {
        let junction = holder_root.join("linkdir");
        let status = alera_core::child_process::windowless_command("cmd")
            .args([
                "/c",
                "mklink",
                "/J",
                &junction.to_string_lossy(),
                &outside_root.to_string_lossy(),
            ])
            .status()
            .unwrap();
        assert!(status.success(), "mklink /J failed");
        assert!(
            open_verified_image(&junction.join("target.png"), 1024).is_none(),
            "junction target must not be followed"
        );
    }

    #[cfg(unix)]
    {
        let link = holder_root.join("link.png");
        std::os::unix::fs::symlink(&real_img, &link).unwrap();
        assert!(open_verified_image(&link, 1024).is_none());
        let linkdir = holder_root.join("linkdir");
        std::os::unix::fs::symlink(&outside_root, &linkdir).unwrap();
        assert!(open_verified_image(&linkdir.join("target.png"), 1024).is_none());
    }
}

#[test]
fn enforces_size_count_and_total_storage_limits() {
    let runtime = plain_tempdir("runtime");
    let pictures = plain_tempdir("pics");
    let root = dunce::canonicalize(pictures.path()).unwrap();
    let mut paths = Vec::new();
    for index in 0..4 {
        let path = root.join(format!("img-{index}.png"));
        let mut bytes = PNG.to_vec();
        bytes.resize(100, b'x');
        write_file(&path, &bytes);
        paths.push(path);
    }
    let big = root.join("big.png");
    let mut big_bytes = PNG.to_vec();
    big_bytes.resize(300, b'y');
    write_file(&big, &big_bytes);

    let msg_id = uuid::Uuid::new_v4().to_string();
    let text = format!(
        "{}\n{}\n{}\n{}\n{}",
        big.display(),
        paths[0].display(),
        paths[1].display(),
        paths[2].display(),
        paths[3].display(),
    );
    let found = extract_report_images(&text, None);
    let copied = copy_report_images(
        runtime.path(),
        &msg_id,
        found,
        0,
        HashSet::new(),
        CopyLimits {
            max_bytes: 150,
            max_per_message: 2,
            max_total_bytes: 250,
        },
    );
    // big.png exceeds max_bytes (150); img-0 and img-1 fit; img-2 hits count/total limit.
    let names: Vec<String> = copied.iter().map(|(item, _)| item.name.clone()).collect();
    assert_eq!(names, vec!["img-0.png", "img-1.png"]);

    // Total storage cap prevents copying another image into a second message.
    let msg_id_2 = uuid::Uuid::new_v4().to_string();
    let second = copy_report_images(
        runtime.path(),
        &msg_id_2,
        extract_report_images(&paths[2].display().to_string(), None),
        0,
        HashSet::new(),
        CopyLimits {
            max_bytes: 150,
            max_per_message: 2,
            max_total_bytes: 250,
        },
    );
    assert!(second.is_empty());

    // Orphan cleanup removes directories no longer marked live.
    let dirs = list_picture_dirs(runtime.path());
    assert_eq!(dirs, vec![msg_id.clone()]);
    remove_orphan_picture_dirs(runtime.path(), &dirs, &HashSet::new());
    assert!(!runtime
        .path()
        .join(REPORT_PICTURES_DIR)
        .join(&msg_id)
        .exists());
}

#[tokio::test]
async fn report_picture_survives_source_delete_dedups_desktop_ignores_user_and_cleans_up() {
    let mut fixture = room().await;
    let external = plain_tempdir("ext");
    let ext_root = dunce::canonicalize(external.path()).unwrap();
    let shot = ext_root.join("screen.png");
    write_file(&shot, PNG);
    let shot_fwd = shot.to_string_lossy().replace('\\', "/");

    let chat = RoomChat {
        chat_id: fixture.chat.clone(),
        project_id: Some("project".into()),
        bot_id: fixture.bot.clone(),
        posted_sequence: 0,
    };
    // 1. User-typed path must never be auto-attached.
    let user_id = uuid::Uuid::new_v4().to_string();
    fixture
        .actor
        .runtime_store
        .post_room_message(
            NewRoomMessage {
                id: user_id.clone(),
                project_id: Some("project".into()),
                workspace_id: None,
                text: format!("User typed {shot_fwd}"),
                reply_to: None,
                target: None,
                attachments: Vec::new(),
            },
            Utc::now(),
        )
        .await
        .unwrap();
    assert!(!fixture.actor.attach_report_pictures(&user_id).await);
    assert!(fixture.actor.files_of(&user_id).await.unwrap().is_empty());

    // 2. Bot report with external forward-slash image gets copied into attachments.
    let missing = ext_root.join("missing.png");
    let answer = alera_core::runtime::RoomAnswer {
        bot_name: "Scout".into(),
        text: format!("Report done: {shot_fwd} and {}", missing.display()),
        about: None,
    };
    let ids = fixture
        .actor
        .runtime_store
        .post_room_answer_ids(
            &chat,
            10,
            Some(answer),
            &[],
            alera_core::runtime::RoomAnswerPostOptions {
                state: alera_core::runtime::RoomDelivery::Answered,
                step: None,
                now: Utc::now(),
            },
        )
        .await
        .unwrap()
        .unwrap();
    let report_id = ids.into_iter().next().unwrap();
    assert!(fixture.actor.attach_report_pictures(&report_id).await);

    // While the original still exists, desktop must show only the copied attachment (no duplicate namedFiles).
    let _ = page(&mut fixture).await;
    fixture.actor.rooms.files.settle().await;
    let shown_live = page(&mut fixture).await;
    let report_live = shown_live["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == report_id)
        .unwrap()
        .clone();
    assert_eq!(report_live["attachments"].as_array().unwrap().len(), 1);
    if let Some(named) = report_live.get("namedFiles").and_then(Value::as_array) {
        assert!(
            named.iter().all(|item| item["name"] != "screen.png"),
            "desktop must not duplicate copied report picture while source exists: {named:?}"
        );
    }

    // Delete original file right away; attachment must remain readable.
    fs::remove_file(&shot).unwrap();

    fixture.actor.rooms.files.settle().await;
    let shown = page(&mut fixture).await;
    let report_msg = shown["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == report_id)
        .unwrap()
        .clone();
    assert_eq!(report_msg["attachments"].as_array().unwrap().len(), 1);
    assert_eq!(report_msg["attachments"][0]["name"], "screen.png");
    assert_eq!(report_msg["attachments"][0]["image"], true);
    let copied_path = report_msg["attachments"][0]["path"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(fs::read(&copied_path).unwrap(), PNG);
    if let Some(named) = report_msg.get("namedFiles").and_then(Value::as_array) {
        assert!(
            named.iter().all(|item| item["name"] != "screen.png"),
            "desktop must not duplicate copied report picture: {named:?}"
        );
    }

    // Remote payload strips path and keeps opaque 32-hex ref for reading via attachment_content.
    let mut remote_msg = report_msg.clone();
    hide_message_paths(&mut remote_msg);
    let remote_att = &remote_msg["attachments"][0];
    assert!(remote_att.get("path").is_none());
    assert_eq!(remote_att["image"], true);
    let reference = remote_att["ref"].as_str().unwrap().to_owned();
    assert_eq!(reference.len(), 32);

    // Deleting the message cascades DB rows and orphan cleanup deletes the copied folder.
    let message_dir = fixture
        .actor
        .runtime_dir
        .join(REPORT_PICTURES_DIR)
        .join(&report_id);
    assert!(message_dir.exists());
    sqlx::query("DELETE FROM roomMessages WHERE id=?")
        .bind(&report_id)
        .execute(fixture.actor.runtime_store.pool())
        .await
        .unwrap();
    fixture.actor.cleanup_orphan_report_pictures().await;
    assert!(!message_dir.exists());

    // Ensure RoomAuthor::User guard also passes compiler check.
    let _ = json!(RoomAuthor::User);
}
