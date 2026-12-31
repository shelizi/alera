//! What a terminal tab shows for a title. Windows gives a console the full
//! path of its program as the title until the program sets one.

/// Only the file name when `title` is the path of a program, and otherwise
/// `title` unchanged. Classic has the same rule.
pub fn shown_terminal_title(title: &str) -> &str {
    let bytes = title.as_bytes();
    let drive = bytes.len() > 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/');
    if !drive && !title.starts_with("\\\\") {
        return title;
    }
    let name = &title[title.rfind(['\\', '/']).map_or(0, |at| at + 1)..];
    let program = name.rsplit_once('.').is_some_and(|(_, extension)| {
        ["exe", "cmd", "bat", "com"]
            .iter()
            .any(|known| extension.eq_ignore_ascii_case(known))
    });
    if program {
        name
    } else {
        title
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_program_path_is_shortened() {
        assert_eq!(
            shown_terminal_title(r"C:\Program Files\Alera\alera.exe"),
            "alera.exe"
        );
        assert_eq!(shown_terminal_title(r"\\host\tools\Agent.CMD"), "Agent.CMD");
        for title in [
            "Fix the login",
            r"C:\work\alera",
            r"C:\WINDOWS\system32\cmd.exe - ping localhost",
            "Read tool/build.exe",
            "/home/user/project",
        ] {
            assert_eq!(shown_terminal_title(title), title);
        }
    }
}
