//! What a click on a file of a chat message may do. A message must never be
//! able to start a program.
use crate::markdown_references::is_previewable;
use std::{fs::File, io::Read, path::Path};

/// More of a text is not shown.
pub const TEXT_LIMIT: usize = 1024 * 1024;
const LOOKED_AT: usize = 8192;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatFile {
    Missing,
    Picture,
    /// Text with whether something was left out.
    Text { text: String, cut: bool },
    /// The same, shown as Markdown or as a drawing.
    Document { text: String, cut: bool },
    /// Only shown in its folder.
    Program,
    /// For the program that the system has for it.
    Other,
}

pub fn is_picture_path(path: &Path) -> bool {
    has_ending(path, &["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico"])
}

/// Whether opening it with the system would run it.
pub fn runs(path: &Path) -> bool {
    let known = [
        "exe", "com", "scr", "pif", "bat", "cmd", "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf",
        "wsh", "hta", "msi", "msix", "appx", "msc", "cpl", "dll", "lnk", "url", "reg", "jar",
        "app", "command", "tool", "workflow", "pkg", "dmg", "desktop", "appimage", "sh", "run",
        "deb", "rpm", "scpt", "inf", "settingcontent-ms",
    ];
    // Windows ignores dots and spaces at the end of a name.
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    has_ending(Path::new(name.trim_end_matches(['.', ' '])), &known) || may_execute(path)
}

fn has_ending(path: &Path, known: &[&str]) -> bool {
    let ending = path.extension().and_then(|ending| ending.to_str());
    ending.is_some_and(|ending| known.iter().any(|known| ending.eq_ignore_ascii_case(known)))
}

#[cfg(unix)]
fn may_execute(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::metadata(path).is_ok_and(|file| file.is_file() && file.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn may_execute(_: &Path) -> bool {
    false
}

/// Reads the disk, so never on the thread that draws.
pub fn look_at(path: &Path) -> ChatFile {
    let Ok(found) = std::fs::metadata(path) else {
        return ChatFile::Missing;
    };
    let outside = || if runs(path) { ChatFile::Program } else { ChatFile::Other };
    if !found.is_file() {
        return outside();
    }
    if is_picture_path(path) {
        return ChatFile::Picture;
    }
    let mut bytes = Vec::new();
    let read = File::open(path)
        .and_then(|file| file.take(TEXT_LIMIT as u64 + 1).read_to_end(&mut bytes));
    let cut = bytes.len() > TEXT_LIMIT;
    bytes.truncate(TEXT_LIMIT);
    match read.ok().and_then(|_| text_of(&bytes, cut)) {
        Some(text) if is_previewable(path) => ChatFile::Document { text, cut },
        Some(text) => ChatFile::Text { text, cut },
        None => outside(),
    }
}

/// None when it is no text. What was cut may end inside a character.
fn text_of(bytes: &[u8], cut: bool) -> Option<String> {
    let wide = |order: fn([u8; 2]) -> u16| {
        let units = bytes[2..].chunks_exact(2).map(|pair| order([pair[0], pair[1]]));
        let mut text = char::decode_utf16(units).collect::<Vec<_>>();
        if cut && text.last().is_some_and(Result::is_err) {
            text.pop();
        }
        text.into_iter().collect::<Result<String, _>>().ok()
    };
    let text = match bytes {
        [0xff, 0xfe, ..] => wide(u16::from_le_bytes)?,
        [0xfe, 0xff, ..] => wide(u16::from_be_bytes)?,
        _ => {
            let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
            if bytes[..bytes.len().min(LOOKED_AT)].contains(&0) {
                return None;
            }
            match std::str::from_utf8(bytes) {
                Ok(text) => text.to_owned(),
                Err(error) if cut && error.error_len().is_none() => {
                    String::from_utf8_lossy(&bytes[..error.valid_up_to()]).into_owned()
                }
                Err(_) => return None,
            }
        }
    };
    Some(text.replace("\r\n", "\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(name: &str, bytes: &[u8]) -> ChatFile {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        look_at(&path)
    }

    fn text(text: &str) -> ChatFile {
        ChatFile::Text { text: text.into(), cut: false }
    }

    #[test]
    fn chat_files_are_text_by_what_they_hold() {
        assert_eq!(found("notes", b"a\r\nb"), text("a\nb"));
        assert_eq!(found("wide.txt", b"\xff\xfea\0b\0"), text("ab"));
        assert_eq!(found("wide.txt", b"\xfe\xff\0a\0b"), text("ab"));
        assert_eq!(found("x.txt", b"a\0b"), ChatFile::Other);
        assert_eq!(found("x.txt", b"a\xffb"), ChatFile::Other);
        assert_eq!(found("Shot.PNG", b"no matter"), ChatFile::Picture);
        assert!(matches!(found("a.md", b"# A"), ChatFile::Document { .. }));
    }

    #[test]
    fn chat_files_never_run_a_program() {
        assert_eq!(found("setup.EXE", b"MZ\0"), ChatFile::Program);
        assert_eq!(found("link.lnk", b"L\0"), ChatFile::Program);
        assert_eq!(found("go.bat", b"echo"), text("echo"));
        assert_eq!(found("data.bin", b"\0"), ChatFile::Other);
        assert!(runs(Path::new("C:/a/tool.exe. ")) && !runs(Path::new("a/b.pdf")));
    }

    #[test]
    fn chat_files_may_be_folders_or_gone() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(look_at(folder.path()), ChatFile::Other);
        assert_eq!(look_at(&folder.path().join("gone")), ChatFile::Missing);
    }

    #[test]
    fn chat_files_that_are_long_are_cut_between_two_characters() {
        let mut long = vec![b'a'; TEXT_LIMIT - 1];
        long.extend("é and more".as_bytes());
        let ChatFile::Text { text, cut } = found("long.txt", &long) else {
            panic!("no text");
        };
        assert!(cut && text.len() == TEXT_LIMIT - 1);
    }
}
