//! Files and pictures that accompany a message.
use super::*;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use std::io::{Seek, Write};

pub(crate) const MAX_ATTACHMENTS: usize = 10;
const MAX_UPLOAD: u64 = 10 * 1024 * 1024;
/// What providers accept for one picture, and what one message may carry.
const MAX_PICTURE: u64 = 5 * 1024 * 1024;
const MAX_PICTURES: u64 = 10 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Attachment {
    /// Set for uploads, so the message can be edited and sent again.
    pub(crate) id: Option<String>,
    pub(crate) name: String,
    pub(crate) path: PathBuf,
}

fn picture(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => return None,
    })
}

/// The end of a name survives, because it says what kind of file it is.
fn safe_name(name: &str) -> String {
    let name: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    let name = name.trim_matches(['.', ' ']);
    let skip = name.chars().count().saturating_sub(80);
    let name: String = name.chars().skip(skip).collect();
    if name.is_empty() {
        "file".into()
    } else {
        name
    }
}

fn uploads(folder: &Path, session: &str) -> PathBuf {
    folder.join("attachments").join(session)
}

fn canonical(id: &str) -> bool {
    uuid::Uuid::parse_str(id).is_ok_and(|parsed| parsed.to_string() == id)
}

fn find_in(directory: &Path, upload: &str) -> Option<Attachment> {
    let prefix = format!("{upload}-");
    std::fs::read_dir(directory)
        .ok()?
        .flatten()
        .find_map(|entry| {
            let name = entry
                .file_name()
                .to_str()?
                .strip_prefix(&prefix)?
                .to_owned();
            Some(Attachment {
                id: Some(upload.to_owned()),
                name,
                path: entry.path(),
            })
        })
}

/// A forked chat still refers to the uploads of the one it came from, which
/// lie in the same Agent folder.
fn find(folder: &Path, session: &str, upload: &str) -> Option<Attachment> {
    find_in(&uploads(folder, session), upload).or_else(|| {
        std::fs::read_dir(folder.join("attachments"))
            .ok()?
            .flatten()
            .find_map(|entry| find_in(&entry.path(), upload))
    })
}

/// Adds one part of a file next to the conversation. Parts arrive in order,
/// and repeating the last one after a lost reply is harmless.
pub(crate) fn upload(
    folder: &Path,
    session: &str,
    id: &str,
    name: &str,
    offset: u64,
    data: &str,
) -> std::io::Result<Value> {
    let invalid = || std::io::Error::from(std::io::ErrorKind::InvalidInput);
    if !canonical(id) {
        return Err(invalid());
    }
    let data = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| invalid())?;
    let end = offset + data.len() as u64;
    if data.is_empty() || end > MAX_UPLOAD {
        return Err(invalid());
    }
    alera_core::runtime::prepare_private_runtime_directory(folder)?;
    let directory = uploads(folder, session);
    std::fs::create_dir_all(&directory)?;
    let path = match find(folder, session, id) {
        Some(known) => known.path,
        None if offset == 0 => directory.join(format!("{id}-{}", safe_name(name))),
        None => return Err(invalid()),
    };
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)?;
    let size = file.metadata()?.len();
    if offset != size && end != size {
        return Err(invalid());
    }
    file.seek(std::io::SeekFrom::Start(offset))?;
    file.write_all(&data)?;
    Ok(
        json!({"id":id,"name":safe_name(name),"bytes":end.max(size),"image":picture(&path).is_some()}),
    )
}

/// `[{"id":…}]` names an upload of this conversation, `[{"path":…}]` a file of
/// this computer, which only the desktop may do.
pub(crate) fn resolve(
    folder: &Path,
    session: &str,
    requested: &Value,
    paths: bool,
) -> Result<Vec<Attachment>, &'static str> {
    let items = match requested {
        Value::Null => return Ok(Vec::new()),
        Value::Array(items) if items.len() <= MAX_ATTACHMENTS => items,
        _ => return Err("Too many attachments."),
    };
    items
        .iter()
        .map(|item| {
            if let Some(id) = item["id"].as_str().filter(|id| canonical(id)) {
                return find(folder, session, id).ok_or("An attachment is no longer available.");
            }
            let path = item["path"]
                .as_str()
                .filter(|_| paths)
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .ok_or("Invalid attachment.")?;
            if !path.exists() {
                return Err("An attachment is no longer available.");
            }
            let name = path.file_name().map_or_else(
                || path.display().to_string(),
                |name| name.to_string_lossy().into_owned(),
            );
            Ok(Attachment {
                id: None,
                name,
                path,
            })
        })
        .collect()
}

/// What the conversation remembers about them.
pub(crate) fn listed(attachments: &[Attachment]) -> Value {
    attachments
        .iter()
        .map(
            |item| json!({"id":item.id,"name":item.name,"path":item.path,"image":picture(&item.path).is_some()}),
        )
        .collect()
}

impl ManagementAgent {
    /// The files of each message the running conversation still holds.
    pub(crate) fn live_attachments(&self, id: &str) -> Vec<Value> {
        let Some(run) = self.named.get(id) else {
            return Vec::new();
        };
        let s = state(&run.shared);
        let files = s.events.iter().map(|event| &event.value["attachments"]);
        files.filter(|files| files.is_array()).cloned().collect()
    }
}

/// Pictures travel inside the message when the Agent accepts them. Everything
/// else is a link, which every Agent supports.
pub(super) async fn blocks(attachments: &[Attachment], pictures: bool) -> Vec<Value> {
    let mut blocks = Vec::new();
    let mut room = MAX_PICTURES;
    for item in attachments {
        if let Some(mime) = picture(&item.path).filter(|_| pictures) {
            let size = tokio::fs::metadata(&item.path).await.map_or(0, |m| m.len());
            if size > 0 && size <= MAX_PICTURE.min(room) {
                if let Ok(data) = tokio::fs::read(&item.path).await {
                    room = room.saturating_sub(data.len() as u64);
                    let data = base64::engine::general_purpose::STANDARD.encode(data);
                    blocks.push(json!({"type":"image","mimeType":mime,"data":data}));
                    continue;
                }
            }
        }
        if let Ok(uri) = url::Url::from_file_path(&item.path) {
            blocks.push(json!({"type":"resource_link","uri":uri.as_str(),"name":item.name}));
        }
    }
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn uploads_arrive_in_parts_and_reach_the_agent() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("chat");
        let id = uuid::Uuid::new_v4().to_string();
        let part = |offset, bytes: &[u8]| {
            let data = base64::engine::general_purpose::STANDARD.encode(bytes);
            upload(&folder, "s", &id, "../a:b.PNG", offset, &data)
        };
        assert!(part(2, b"cd").is_err());
        assert_eq!(part(0, b"ab").unwrap()["bytes"], 2);
        part(2, b"cd").unwrap();
        let done = part(2, b"cd").unwrap();
        assert_eq!((&done["bytes"], &done["image"]), (&json!(4), &json!(true)));
        assert!(part(9, b"x").is_err());
        assert!(upload(&folder, "s", "../x", "n", 0, "YQ==").is_err());
        let notes = root.path().join("my notes.txt");
        std::fs::write(&notes, "hi").unwrap();
        let wanted = json!([{"id":id},{"path":notes}]);
        assert!(resolve(&folder, "s", &wanted, false).is_err());
        assert!(resolve(&folder, "fork", &json!([{"id":id}]), false).is_ok());
        assert!(resolve(root.path(), "s", &json!([{"id":id}]), false).is_err());
        let found = resolve(&folder, "s", &wanted, true).unwrap();
        assert_eq!(std::fs::read(&found[0].path).unwrap(), b"abcd");
        assert_eq!(listed(&found)[1]["name"], "my notes.txt");
        let sent = blocks(&found, true).await;
        assert_eq!(sent[0]["mimeType"], "image/png");
        assert_eq!(sent[1]["type"], "resource_link");
        assert!(sent[1]["uri"].as_str().unwrap().ends_with("my%20notes.txt"));
        assert_eq!(blocks(&found, false).await[0]["type"], "resource_link");
    }
}
