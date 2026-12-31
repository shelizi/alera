//! What keys, committed text and pastes send to the PTY.
use super::*;

/// Explicit terminal creation inside an existing Host workspace. The CLI
/// still requires --no-start and an already-running Host; this bridge never
/// starts a runtime, reads a token, or spawns a shell itself.
/// Encode native key-down as raw Host PTY input. Terminal typing and
/// command-bar submit are intentionally distinct; no implicit Enter here.
pub fn encode_terminal_key(
    key: &str,
    key_char: Option<&str>,
    control: bool,
    alt: bool,
    platform: bool,
) -> Option<String> {
    if platform || alt {
        return None;
    }
    let lower = key.to_ascii_lowercase();
    if control {
        if lower.len() == 1 {
            let byte = lower.as_bytes()[0];
            if byte.is_ascii_lowercase() {
                return Some(String::from(char::from(byte - b'a' + 1)));
            }
        }
        return None;
    }
    let sequence = match lower.as_str() {
        "enter" | "return" => "\r",
        "backspace" => "\u{7f}",
        "tab" => "\t",
        "escape" | "esc" => "\u{1b}",
        "up" | "arrowup" => "\u{1b}[A",
        "down" | "arrowdown" => "\u{1b}[B",
        "right" | "arrowright" => "\u{1b}[C",
        "left" | "arrowleft" => "\u{1b}[D",
        "home" => "\u{1b}[H",
        "end" => "\u{1b}[F",
        "delete" => "\u{1b}[3~",
        "pageup" => "\u{1b}[5~",
        "pagedown" => "\u{1b}[6~",
        _ => {
            let printable = key_char.or_else(|| (key.chars().count() == 1).then_some(key))?;
            if printable.is_empty()
                || printable.len() > 128
                || printable.chars().any(char::is_control)
            {
                return None;
            }
            return Some(printable.to_owned());
        }
    };
    Some(sequence.to_owned())
}

/// Use the visible engine's mode-aware encoding for named keys and control
/// letters. Printable text and IME commits deliberately retain the existing
/// keydown/TextInput deduplication path. Alt/platform accelerators are not
/// broadened by this experiment.
pub fn encode_terminal_key_on_screen(
    screen: &VtScreen, key: &str, key_char: Option<&str>,
    control: bool, shift: bool, alt: bool, platform: bool,
) -> Option<String> {
    encode_terminal_key_event_on_screen(screen,key,key_char,control,shift,alt,platform,false).map(|event|event.payload)
}

/// ASCII suppression refers to the original committed character, not the
/// escaped Kitty sequence. KeyUp is permitted only for an accepted native
/// KeyDown from the same screen generation and exact Host identity.
#[derive(Debug,Clone,PartialEq,Eq)]
pub struct TerminalEncodedKey {
    pub payload:String,
    pub ascii_commit:Option<String>,
    pub release_epoch:Option<u64>,
}

fn terminal_raw_ascii(key:&str,key_char:Option<&str>,control:bool,alt:bool,platform:bool)->Option<String>{
    if control||alt||platform{return None;}
    let raw=encode_terminal_key(key,key_char,false,false,false)?;
    (raw.len()==1&&(raw.as_bytes()[0].is_ascii_graphic()||raw==" ")).then_some(raw)
}

pub fn encode_terminal_key_event_on_screen(
    screen:&VtScreen,key:&str,key_char:Option<&str>,
    control:bool,shift:bool,alt:bool,platform:bool,held:bool,
)->Option<TerminalEncodedKey>{
    let ascii_commit=terminal_raw_ascii(key,key_char,control,alt,platform);
    #[cfg(feature = "ghostty-vt-experiment")]
    if !alt && !platform && screen.uses_ghostty(){
        use crate::ghostty_vt::{GhosttyKey,GhosttyKeyInput,GhosttyKeyAction};
        let lower=key.to_ascii_lowercase();
        let flags=screen.ghostty_keyboard_flags()?;
        let control_letter=control&&lower.len()==1&&lower.as_bytes()[0].is_ascii_lowercase();
        let named=matches!(lower.as_str(),"enter"|"return"|"backspace"|"tab"|"escape"|"esc"|
            "up"|"arrowup"|"down"|"arrowdown"|"left"|"arrowleft"|"right"|"arrowright"|
            "home"|"end"|"insert"|"delete"|"pageup"|"pagedown")
            ||lower.strip_prefix('f').and_then(|s|s.parse::<u8>().ok()).is_some_and(|n|(1..=12).contains(&n));
        // The UI's IME/clipboard dispatch runs before this helper. Only
        // ordinary directly typed ASCII with a known physical key is added
        // to native Kitty encoding; Unicode commits stay on TextInput.
        let kitty_ascii=flags!=0&&ascii_commit.is_some()&&GhosttyKey::from_name(&lower).is_some();
        if control_letter || (!control&&named) || (flags!=0&&named) || kitty_ascii {
            let physical=GhosttyKey::from_name(&lower)?;
            let text=if control_letter{lower.as_str()}else if kitty_ascii{ascii_commit.as_deref().unwrap_or("")}else{""};
            let mut input=GhosttyKeyInput::press(physical,text);
            if held{input.action=GhosttyKeyAction::Repeat;}
            input.modifiers.control=control;
            input.modifiers.shift=shift;
            input.unshifted=if lower.len()==1{lower.chars().next()}else if lower=="space"{Some(' ')}else{None};
            if kitty_ascii&&shift&&text!=lower{input.consumed_modifiers.shift=true;}
            if let Some(result)=screen.ghostty_key_bytes(input){
                let bytes=result.ok()?;
                let payload=String::from_utf8(bytes).ok()?;
                if payload.is_empty(){return None;}
                return Some(TerminalEncodedKey{payload,ascii_commit,release_epoch:if flags&2!=0{screen.ghostty_input_epoch()}else{None}});
            }
        }
    }
    let _=(screen,shift,held);
    let payload=encode_terminal_key(key,key_char,control,alt,platform)?;
    Some(TerminalEncodedKey{payload,ascii_commit,release_epoch:None})
}

pub fn encode_terminal_key_release_on_screen(screen:&VtScreen,key:&str,control:bool,shift:bool,alt:bool,platform:bool,epoch:u64)->Option<String>{
    #[cfg(feature = "ghostty-vt-experiment")]
    if screen.ghostty_input_epoch()==Some(epoch)&&screen.ghostty_keyboard_flags().is_some_and(|f|f&2!=0){
        use crate::ghostty_vt::{GhosttyKey,GhosttyKeyInput,GhosttyKeyAction};
        let lower=key.to_ascii_lowercase();
        let mut input=GhosttyKeyInput::press(GhosttyKey::from_name(&lower)?,"");
        input.action=GhosttyKeyAction::Release;
        input.modifiers.control=control;input.modifiers.shift=shift;
        input.modifiers.alt=alt;input.modifiers.super_key=platform;
        input.unshifted=if lower.len()==1{lower.chars().next()}else if lower=="space"{Some(' ')}else{None};
        let bytes=screen.ghostty_key_bytes(input)?.ok()?;
        return (!bytes.is_empty()).then(||String::from_utf8(bytes).ok()).flatten();
    }
    let _=(screen,key,control,shift,alt,platform,epoch);
    None
}

pub fn terminal_focus_payload(screen:&VtScreen,focused:bool)->Option<String>{
    #[cfg(feature = "ghostty-vt-experiment")]
    {
        let bytes=screen.ghostty_focus_bytes(focused)?.ok()?;
        return (!bytes.is_empty()).then(||String::from_utf8(bytes).ok()).flatten();
    }
    #[cfg(not(feature = "ghostty-vt-experiment"))]
    {let _=(screen,focused);None}
}

/// A bounded physical key lease. Output does not retire it; replacing the
/// parser, changing tabs, losing focus or composing text does.
#[derive(Debug,Default)]
pub struct TerminalKeyReleaseGate {
    owner:Option<(TerminalTabContextTarget,u64)>,
    keys:Vec<String>,
}
impl TerminalKeyReleaseGate {
    pub fn clear(&mut self){self.owner=None;self.keys.clear();}
    pub fn record(&mut self,target:&TerminalTabContextTarget,epoch:u64,key:&str){
        if self.owner.as_ref().is_none_or(|(t,e)|t!=target||*e!=epoch){
            self.clear();self.owner=Some((target.clone(),epoch));
        }
        let key=key.to_ascii_lowercase();
        if key.len()<=32&&self.keys.len()<64&&!self.keys.contains(&key){self.keys.push(key);}
    }
    pub fn take(&mut self,target:&TerminalTabContextTarget,epoch:u64,key:&str)->bool{
        if self.owner.as_ref().is_none_or(|(t,e)|t!=target||*e!=epoch){self.clear();return false;}
        let Some(i)=self.keys.iter().position(|k|k.eq_ignore_ascii_case(key))else{return false;};
        self.keys.swap_remove(i);true
    }
}

/// Windows Terminal clipboard shortcuts. Ordinary Ctrl+C must continue to
/// reach the PTY as SIGINT, while Ctrl+Shift+C copies from the focused pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalClipboardShortcut {
    Copy,
    Paste,
}

pub fn terminal_clipboard_shortcut(
    key: &str,
    control: bool,
    shift: bool,
    alt: bool,
    platform: bool,
) -> Option<TerminalClipboardShortcut> {
    if alt {
        return None;
    }
    if platform && !control && !shift {
        return match key.to_ascii_lowercase().as_str() {
            "c" => Some(TerminalClipboardShortcut::Copy),
            "v" => Some(TerminalClipboardShortcut::Paste),
            _ => None,
        };
    }
    if !control || platform {
        return None;
    }
    match (key.to_ascii_lowercase().as_str(), shift) {
        ("c", true) => Some(TerminalClipboardShortcut::Copy),
        ("v", _) => Some(TerminalClipboardShortcut::Paste),
        _ => None,
    }
}

/// Windows/Linux Ctrl+C copies when the focused terminal has an explicit
/// selection; otherwise Ctrl+C continues to reach the PTY as SIGINT (\x03).
pub fn is_terminal_selection_copy_shortcut(
    key: &str,
    control: bool,
    shift: bool,
    alt: bool,
    platform: bool,
) -> bool {
    control && !shift && !alt && !platform && key.eq_ignore_ascii_case("c")
}

/// Classic's terminal selects its whole buffer with this shortcut instead of
/// sending it to the shell.
pub fn is_terminal_select_all_shortcut(key: &str, control: bool, shift: bool, alt: bool, platform: bool) -> bool {
    let (wanted, other) = if cfg!(target_os = "macos") { (platform, control) } else { (control, platform) };
    wanted && !other && !shift && !alt && key.eq_ignore_ascii_case("a")
}

/// Composer text is staged locally, then submitted as one observed Host
/// request with deferred Enter. Never permit embedded escape/control
/// sequences to break the paste frame; its total encoded size is bounded.
pub fn terminal_composer_payload(text: &str, bracketed: bool) -> Option<String> {
    if text.trim().is_empty() || text.chars().any(|ch| ch.is_control() && !matches!(ch, '\r' | '\n' | '\t')) {
        return None;
    }
    terminal_clipboard_payload(text, bracketed)
}

/// Respect Alacritty's live BRACKETED_PASTE mode, keep PTY clipboard input
/// bounded by the existing 4 KiB Host write limit, and reject NUL bytes.
pub fn terminal_clipboard_payload(text: &str, bracketed: bool) -> Option<String> {
    if text.is_empty() || text.contains('\0') {
        return None;
    }
    let payload = if bracketed {
        format!("\x1b[200~{text}\x1b[201~")
    } else {
        text.to_owned()
    };
    (payload.len() <= 4096).then_some(payload)
}

/// A clipboard paste, wrapped like Classic. Control characters that could end
/// the paste frame or run by themselves are dropped, so multiline text is
/// safe to send; without bracketed paste a line break is an Enter key.
pub fn terminal_paste_payload(text: &str, bracketed: bool) -> Option<String> {
    let text: String = text
        .replace("\r\n", "\n")
        .chars()
        .filter(|ch| !ch.is_control() || matches!(ch, '\r' | '\n' | '\t'))
        .collect();
    if text.is_empty() {
        return None;
    }
    Some(if bracketed {
        format!("\x1b[200~{text}\x1b[201~")
    } else {
        text.replace('\n', "\r")
    })
}

/// Parts that each fit one Host write, never splitting a character.
pub fn split_terminal_paste(payload: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut rest = payload;
    while !rest.is_empty() {
        let mut end = rest.len().min(4096);
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        let (part, tail) = rest.split_at(end);
        parts.push(part);
        rest = tail;
    }
    parts
}

#[cfg(test)]
mod terminal_paste_tests {
    use super::{split_terminal_paste, terminal_paste_payload};

    #[test]
    fn multiline_paste_cannot_leave_its_frame() {
        assert_eq!(
            terminal_paste_payload("a\r\nb\x1b[201~c", true).as_deref(),
            Some("\x1b[200~a\nb[201~c\x1b[201~")
        );
        assert_eq!(terminal_paste_payload("a\r\nb\n", false).as_deref(), Some("a\rb\r"));
        assert_eq!(terminal_paste_payload("\0\x1b", true), None);
    }

    #[test]
    fn long_paste_is_split_on_character_boundaries() {
        let text = "\u{4e2d}".repeat(3000);
        let parts = split_terminal_paste(&text);
        assert!(parts.len() > 2 && parts.iter().all(|part| part.len() <= 4096));
        assert_eq!(parts.concat(), text);
    }
}

/// Clipboard input follows the selected backend. Ghostty's unsafe paste
/// refusal is not silently retried through the old encoder. The existing
/// composer is a separate explicit submission flow for multiline commands.
pub fn terminal_clipboard_payload_on_screen(screen: &VtScreen, text: &str) -> Result<String, &'static str> {
    #[cfg(feature = "ghostty-vt-experiment")]
    if let Some(result) = screen.ghostty_paste_bytes(text) {
        return match result {
            Ok(bytes) if !bytes.is_empty() => String::from_utf8(bytes).map_err(|_| "Invalid terminal clipboard encoding"),
            Err(crate::ghostty_vt::GhosttyError::PasteConfirmationRequired) => Err("Unsafe paste blocked; use the terminal composer for multiline commands"),
            _ => Err("Clipboard text empty, invalid or exceeds 4 KiB Host limit"),
        };
    }
    terminal_clipboard_payload(text, screen.bracketed_paste()).ok_or("Clipboard text empty, NUL-containing or exceeds 4 KiB Host limit")
}

/// IME owns Unicode commits. Ordinary ASCII keys must use KeyDown because
/// GPUI/Windows may not send EntityInputHandler events for plain typing.
pub fn is_text_input_keystroke(
    key: &str,
    key_char: Option<&str>,
    control: bool,
    alt: bool,
    platform: bool,
) -> bool {
    if control || alt || platform {
        return false;
    }
    key_char.is_some_and(|text| text.chars().any(|ch| !ch.is_ascii() && !ch.is_control()))
        || (key.chars().count() == 1 && key.chars().any(|ch| !ch.is_ascii()))
}

/// One routing decision shared by both Terminal panes. While native IME
/// text is marked, candidate navigation, phonetic ASCII and even shortcuts
/// must not reach the Host PTY. Native Unicode commits take the input handler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalKeyDispatch {
    Composing,
    NativeText,
    Clipboard(TerminalClipboardShortcut),
    Pty,
}

pub fn terminal_key_dispatch(
    key: &str,
    key_char: Option<&str>,
    control: bool,
    shift: bool,
    alt: bool,
    platform: bool,
    composing: bool,
    native_ime_mode: bool,
) -> TerminalKeyDispatch {
    if composing {
        TerminalKeyDispatch::Composing
    } else if let Some(shortcut) = terminal_clipboard_shortcut(key, control, shift, alt, platform) {
        TerminalKeyDispatch::Clipboard(shortcut)
    } else if is_text_input_keystroke(key, key_char, control, alt, platform) {
        TerminalKeyDispatch::NativeText
    } else if native_ime_mode
        && !control
        && !alt
        && !platform
        && (key.eq_ignore_ascii_case("space")
            || (key.len() == 1 && key.as_bytes()[0].is_ascii_graphic())
            || key_char.is_some_and(|text| {
                !text.is_empty() && text.chars().all(|ch| ch.is_ascii_graphic() || ch == ' ')
            }))
    {
        // A CJK IME can consume ASCII before TSF emits its first marked preedit.
        TerminalKeyDispatch::NativeText
    } else {
        TerminalKeyDispatch::Pty
    }
}

/// Only suppresses recently forwarded KeyDown ASCII. Paste, unicode
/// injection and Windows IME can deliver text without any preceding KeyDown,
/// which must still reach Host. Owned by the single Native input surface.
#[derive(Debug, Default)]
pub struct TerminalTextCommitGate {
    recent_raw_keys: VecDeque<(String, Instant)>,
}

impl TerminalTextCommitGate {
    const RECENT_WINDOW: Duration = Duration::from_millis(160);
    const MAX_RECENT_KEYS: usize = 64;

    fn expire(&mut self, now: Instant) {
        while self
            .recent_raw_keys
            .front()
            .is_some_and(|(_, time)| now.saturating_duration_since(*time) > Self::RECENT_WINDOW)
        {
            self.recent_raw_keys.pop_front();
        }
    }

    pub fn note_raw_ascii_key(&mut self, text: &str, now: Instant) {
        if text.len() != 1 || !(text.as_bytes()[0].is_ascii_graphic() || text == " ") {
            return;
        }
        self.expire(now);
        if self.recent_raw_keys.len() >= Self::MAX_RECENT_KEYS {
            self.recent_raw_keys.pop_front();
        }
        self.recent_raw_keys.push_back((text.to_owned(), now));
    }

    pub fn should_forward(&mut self, text: &str, was_marked: bool, now: Instant) -> bool {
        self.expire(now);
        if text.is_empty() {
            return false;
        }
        if was_marked || !text.is_ascii() {
            return true;
        }
        // TextInput may batch characters. Match only exact previously sent
        // sequences, never suppress arbitrary ASCII text without KeyDown.
        for start in 0..self.recent_raw_keys.len() {
            let mut joined = String::new();
            for end in start..self.recent_raw_keys.len() {
                joined.push_str(&self.recent_raw_keys[end].0);
                if joined == text {
                    for _ in start..=end {
                        self.recent_raw_keys.remove(start);
                    }
                    return false;
                }
                if !text.starts_with(&joined) {
                    break;
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod direct_text_input_tests {
    use super::*;

    #[test]
    fn ascii_text_commit_without_keydown_reaches_host_but_duplicate_keydown_does_not() {
        let now = Instant::now();
        let mut gate = TerminalTextCommitGate::default();
        // Unicode SendInput, paste and some Windows IMEs deliver characters
        // through TextInput without a matching KeyDown.
        assert!(gate.should_forward("echo GPUI_NATIVE_OK", false, now));
        assert!(gate.should_forward("a", false, now));
        gate.note_raw_ascii_key("a", now);
        assert!(!gate.should_forward("a", false, now + Duration::from_millis(5)));
        // A later unrelated text event is no longer a duplicate.
        assert!(gate.should_forward("a", false, now + Duration::from_secs(1)));
    }

    #[test]
    fn unicode_commits_and_multi_character_keydown_coalescing_preserve_order() {
        let now = Instant::now();
        let mut gate = TerminalTextCommitGate::default();
        gate.note_raw_ascii_key("e", now);
        gate.note_raw_ascii_key("c", now);
        gate.note_raw_ascii_key("h", now);
        gate.note_raw_ascii_key("o", now);
        assert!(!gate.should_forward("echo", false, now + Duration::from_millis(8)));
        assert!(gate.should_forward("echo", false, now + Duration::from_millis(9)));
        gate.note_raw_ascii_key("x", now);
        assert!(gate.should_forward("貓", true, now + Duration::from_millis(10)));
        assert!(!gate.should_forward("x", false, now + Duration::from_millis(12)));
    }

    #[test]
    fn ascii_keys_reach_raw_host_while_unicode_uses_ime_commit() {
        assert!(!is_text_input_keystroke(
            "a",
            Some("a"),
            false,
            false,
            false
        ));
        assert!(!is_text_input_keystroke(
            "space",
            Some(" "),
            false,
            false,
            false
        ));
        assert!(is_text_input_keystroke(
            "中",
            Some("中"),
            false,
            false,
            false
        ));
        assert!(!is_text_input_keystroke("enter", None, false, false, false));
        assert!(!is_text_input_keystroke(
            "backspace",
            None,
            false,
            false,
            false
        ));
        assert!(!is_text_input_keystroke("a", Some("a"), true, false, false));
        assert!(!is_text_input_keystroke("left", None, false, false, false));
    }
}

#[cfg(test)]
mod composer_payload_tests {
    use super::terminal_composer_payload;

    #[test]
    fn composer_preserves_multiline_unicode_and_live_bracketed_mode() {
        assert_eq!(terminal_composer_payload("中文\nhello", false).unwrap(), "中文\nhello");
        assert_eq!(terminal_composer_payload("中文\nhello", true).unwrap(), "\x1b[200~中文\nhello\x1b[201~");
        assert!(terminal_composer_payload(&"a".repeat(4096), false).is_some());
        assert!(terminal_composer_payload(&"a".repeat(4084), true).is_some());
        assert!(terminal_composer_payload(&"a".repeat(4085), true).is_none());
        for invalid in ["", " \n ", "\0", "x\x1b[201~", "x\x03"] {
            assert!(terminal_composer_payload(invalid, true).is_none());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_terminal_clipboard_shortcuts_and_bracketed_paste_are_safe() {
        use super::TerminalClipboardShortcut::{Copy, Paste};
        assert_eq!(
            terminal_clipboard_shortcut("c", true, true, false, false),
            Some(Copy)
        );
        assert_eq!(
            terminal_clipboard_shortcut("V", true, true, false, false),
            Some(Paste)
        );
        assert_eq!(
            terminal_clipboard_shortcut("v", true, false, false, false),
            Some(Paste)
        );
        assert_eq!(
            terminal_clipboard_shortcut("c", true, false, false, false),
            None
        );
        assert_eq!(
            terminal_clipboard_shortcut("v", true, true, true, false),
            None
        );
        assert_eq!(
            terminal_clipboard_shortcut("v", true, true, false, true),
            None
        );
        assert_eq!(
            terminal_clipboard_shortcut("c", false, false, false, true),
            Some(Copy)
        );
        assert_eq!(
            terminal_clipboard_shortcut("v", false, false, false, true),
            Some(Paste)
        );
        assert!(is_terminal_selection_copy_shortcut("c", true, false, false, false));
        assert!(is_terminal_selection_copy_shortcut("C", true, false, false, false));
        assert!(!is_terminal_selection_copy_shortcut("c", true, true, false, false));
        assert!(!is_terminal_selection_copy_shortcut("c", false, false, false, true));
        assert_eq!(
            terminal_clipboard_payload("echo 中文", false),
            Some("echo 中文".to_owned())
        );
        assert_eq!(
            terminal_clipboard_payload("one\ntwo", true),
            Some("\x1b[200~one\ntwo\x1b[201~".to_owned())
        );
        assert!(terminal_clipboard_payload("", false).is_none());
        assert!(terminal_clipboard_payload("bad\0payload", false).is_none());
        assert!(terminal_clipboard_payload(&"x".repeat(4096), true).is_none());
    }

    #[test]
    fn native_ime_preedit_blocks_raw_pty_keys_and_clipboard_shortcuts() {
        use TerminalClipboardShortcut::{Copy, Paste};
        use TerminalKeyDispatch::{Clipboard, Composing, NativeText, Pty};

        // Phonetic ASCII and candidate-navigation keys belong to the IME.
        for (key, key_char, ctrl, shift) in [
            ("s", Some("s"), false, false),
            ("space", Some(" "), false, false),
            ("backspace", None, false, false),
            ("enter", None, false, false),
            ("c", Some("c"), true, true),
            ("v", Some("v"), true, true),
            ("c", Some("c"), true, false),
        ] {
            assert_eq!(
                terminal_key_dispatch(key, key_char, ctrl, shift, false, false, true, false),
                Composing,
                "{key} must stay with native IME until it commits"
            );
        }

        // After commit, Host keys and clipboard shortcuts are restored.
        assert_eq!(
            terminal_key_dispatch("s", Some("s"), false, false, false, false, false, false),
            Pty
        );
        assert_eq!(
            terminal_key_dispatch("enter", None, false, false, false, false, false, false),
            Pty
        );
        assert_eq!(
            terminal_key_dispatch("c", None, true, true, false, false, false, false),
            Clipboard(Copy)
        );
        assert_eq!(
            terminal_key_dispatch("v", None, true, true, false, false, false, false),
            Clipboard(Paste)
        );
        assert_eq!(
            terminal_key_dispatch("c", None, true, false, false, false, false, false),
            Pty
        );
        assert_eq!(
            terminal_key_dispatch("中", Some("中"), false, false, false, false, false, false),
            NativeText
        );
    }

    #[test]
    fn active_windows_native_ime_routes_first_phonetic_key_to_text_input() {
        use TerminalClipboardShortcut::Copy;
        use TerminalKeyDispatch::{Clipboard, NativeText, Pty};

        // IME may consume the first phonetic key before GPUI receives a
        // marked-text callback. Do not leak that ASCII key into the PTY.
        assert_eq!(
            terminal_key_dispatch("s", Some("s"), false, false, false, false, false, true),
            NativeText
        );
        assert_eq!(
            terminal_key_dispatch("space", Some(" "), false, false, false, false, false, true),
            NativeText
        );
        // Chinese keyboard present but English/alphanumeric mode selected.
        assert_eq!(
            terminal_key_dispatch("s", Some("s"), false, false, false, false, false, false),
            Pty
        );
        // Non-printable keys and Ctrl+C remain valid PTY controls unless
        // a native marked composition is actively in progress.
        assert_eq!(
            terminal_key_dispatch("enter", None, false, false, false, false, false, true),
            Pty
        );
        assert_eq!(
            terminal_key_dispatch("c", None, true, false, false, false, false, true),
            Pty
        );
        assert_eq!(
            terminal_key_dispatch("c", None, true, true, false, false, false, true),
            Clipboard(Copy)
        );
        assert_eq!(
            terminal_key_dispatch("s", Some("s"), false, false, true, false, false, true),
            Pty
        );
    }

    #[test]
    fn raw_native_terminal_key_encoding_preserves_pty_control_and_unicode() {
        assert_eq!(
            encode_terminal_key("up", None, false, false, false),
            Some("\u{1b}[A".into())
        );
        assert_eq!(
            encode_terminal_key("backspace", None, false, false, false),
            Some("\u{7f}".into())
        );
        assert_eq!(
            encode_terminal_key("enter", None, false, false, false),
            Some("\r".into())
        );
        assert_eq!(
            encode_terminal_key("c", None, true, false, false),
            Some("\u{3}".into())
        );
        assert_eq!(
            encode_terminal_key("d", None, true, false, false),
            Some("\u{4}".into())
        );
        assert_eq!(
            encode_terminal_key("a", Some("中"), false, false, false),
            Some("中".into())
        );
        assert!(encode_terminal_key("v", Some("v"), false, false, true).is_none());
        assert!(encode_terminal_key("a", Some("a"), false, true, false).is_none());
        assert!(encode_terminal_key("key", Some("\0"), false, false, false).is_none());
    }

    #[cfg(feature = "ghostty-vt-experiment")]
    #[test]
    fn ghostty_kitty_ascii_commit_gate_keeps_original_text(){
        let mut screen=VtScreen::new(5,40);
        screen.start_ghostty(true);
        screen.feed_ghostty_raw(b"\x1b[>11u");
        let key=encode_terminal_key_event_on_screen(&screen,"a",Some("a"),false,false,false,false,false).unwrap();
        assert_eq!(key.ascii_commit.as_deref(),Some("a"));
        assert!(key.payload.starts_with("\x1b["));
        assert!(key.release_epoch.is_some());
        let release=encode_terminal_key_release_on_screen(&screen,"a",false,false,false,false,key.release_epoch.unwrap()).unwrap();
        assert_eq!(release,"\x1b[97;1:3u");
    }

    #[cfg(feature = "ghostty-vt-experiment")]
    #[test]
    fn ghostty_visible_input_routes_special_keys_and_paste_without_reencoding_text() {
        let mut screen = VtScreen::new(5,40);
        screen.start_ghostty(true);
        let raw = b"\x1b[?1h\x1b[?2004h";
        screen.feed_ghostty_raw(raw);
        screen.feed(std::str::from_utf8(raw).unwrap());
        assert_eq!(encode_terminal_key_on_screen(&screen,"up",None,false,false,false,false).as_deref(),Some("\x1bOA"));
        assert_eq!(encode_terminal_key_on_screen(&screen,"c",None,true,false,false,false).as_deref(),Some("\x03"));
        assert_eq!(encode_terminal_key_on_screen(&screen,"tab",None,false,true,false,false).as_deref(),Some("\x1b[Z"));
        assert_eq!(encode_terminal_key_on_screen(&screen,"a",Some("A"),false,true,false,false).as_deref(),Some("A"));
        assert!(encode_terminal_key_on_screen(&screen,"a",None,false,false,true,false).is_none());
        assert_eq!(terminal_clipboard_payload_on_screen(&screen,"中文\nOK").unwrap(),"\x1b[200~中文\nOK\x1b[201~");
        assert!(terminal_clipboard_payload_on_screen(&screen,"bad\x1b[201~").is_err());
        screen.disable_ghostty();
        assert_eq!(encode_terminal_key_on_screen(&screen,"up",None,false,false,false,false).as_deref(),Some("\x1b[A"));
    }
}
