//! The management panel in a window of its own: what is remembered of it, where
//! it opens, what a key does, and the shortcut that works in any program.
//! Nothing here touches a window or the system.
use crate::shared_keyboard::Chord;
use serde_json::{json, Value};
use std::{fs, io, path::Path};

const FILE: &str = "management-window-gpui-v1.json";
const MAX_FILE: u64 = 4096;

/// Left, top, width and height in device pixels.
pub type Place = [i32; 4];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    /// Without the taskbar.
    pub area: Place,
    pub scale: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FloatingChoice {
    /// Whether the panel was last in its own window.
    pub floats: bool,
    pub keep_on_top: bool,
    pub place: Option<Place>,
}

impl Default for FloatingChoice {
    fn default() -> Self {
        Self {
            floats: false,
            keep_on_top: true,
            place: None,
        }
    }
}

impl FloatingChoice {
    /// Anything unreadable gives the defaults.
    pub fn load(directory: &Path) -> Self {
        Self::read(directory).unwrap_or_default()
    }

    fn read(directory: &Path) -> Option<Self> {
        let path = directory.join(FILE);
        if fs::metadata(&path).ok()?.len() > MAX_FILE {
            return None;
        }
        let value: Value = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
        if value["version"] != 1 {
            return None;
        }
        let place: Option<Place> = serde_json::from_value(value["place"].clone()).ok()?;
        Some(Self {
            floats: value["floats"] == true,
            keep_on_top: value["keepOnTop"] != false,
            place: place.filter(|place| place[2] > 0 && place[3] > 0),
        })
    }

    pub fn save(&self, directory: &Path) -> io::Result<()> {
        fs::create_dir_all(directory)?;
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        let value = json!({"version":1,"floats":self.floats,
            "keepOnTop":self.keep_on_top,"place":self.place});
        serde_json::to_writer(&mut file, &value)?;
        file.persist(directory.join(FILE))
            .map_err(|error| error.error)?;
        Ok(())
    }
}

fn shared(a: Place, b: Place) -> (i32, i32) {
    let side = |at: usize| {
        let from = i64::from(a[at].max(b[at]));
        let a = i64::from(a[at]) + i64::from(a[at + 2]);
        let b = i64::from(b[at]) + i64::from(b[at + 2]);
        (a.min(b) - from).clamp(0, i64::from(i32::MAX)) as i32
    };
    (side(0), side(1))
}

fn most_shared(place: Option<Place>, screens: &[Screen]) -> Option<&Screen> {
    let area = |screen: &Screen| {
        let (width, height) = shared(place.unwrap_or_default(), screen.area);
        i64::from(width) * i64::from(height)
    };
    let mut best = screens.first()?;
    for screen in &screens[1..] {
        if area(screen) > area(best) {
            best = screen;
        }
    }
    Some(best)
}

/// The last place, moved back into view when its title cannot be reached, or
/// at first the right edge of the screen that Alera is on.
pub fn opening_place(last: Option<Place>, main: Option<Place>, screens: &[Screen]) -> Place {
    if let Some(place) = last {
        let title = [place[0], place[1], place[2], place[3].min(40)];
        let reached = screens.iter().any(|screen| {
            let (width, height) = shared(title, screen.area);
            width >= place[2].min(100) && height >= title[3].min(20)
        });
        let Some(screen) = most_shared(last, screens).filter(|_| !reached) else {
            return place;
        };
        let [left, top, width, height] = screen.area;
        let size = [place[2].min(width), place[3].min(height)];
        return [
            place[0].clamp(left, left + width - size[0]),
            place[1].clamp(top, top + height - size[1]),
            size[0],
            size[1],
        ];
    }
    let Some(screen) = most_shared(main, screens) else {
        return [80, 80, 420, 720];
    };
    let [left, top, width, height] = screen.area;
    let own = [
        ((420. * screen.scale) as i32).min(width),
        ((720. * screen.scale) as i32).min(height),
    ];
    [
        left + width - own[0],
        top + (height - own[1]) / 2,
        own[0],
        own[1],
    ]
}

/// What is on screen when a key or button is pressed.
#[derive(Debug, Clone, Copy, Default)]
pub struct Shown {
    pub window: bool,
    /// Whether the floating window has the keyboard.
    pub keyboard: bool,
    pub dock: bool,
    /// Whether the panel was last floating, and can be.
    pub floats: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelMove {
    ToggleDock,
    OpenWindow,
    RaiseWindow,
    CloseWindow,
}

impl Shown {
    /// The shortcut in a window of Alera: where the panel was last.
    pub fn on_key(self) -> PanelMove {
        match self.on_button() {
            PanelMove::RaiseWindow if self.keyboard => PanelMove::CloseWindow,
            other => other,
        }
    }

    /// The shortcut in any program: always the floating window.
    pub fn on_key_anywhere(self) -> PanelMove {
        match (self.window, self.keyboard) {
            (false, _) => PanelMove::OpenWindow,
            (true, false) => PanelMove::RaiseWindow,
            (true, true) => PanelMove::CloseWindow,
        }
    }

    pub fn on_button(self) -> PanelMove {
        if self.window {
            PanelMove::RaiseWindow
        } else if self.floats && !self.dock {
            PanelMove::OpenWindow
        } else {
            PanelMove::ToggleDock
        }
    }
}

/// A key with its modifiers, in the numbers of Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SystemKey {
    pub modifiers: u32,
    pub key: u32,
}

/// None for a key that Windows has no fixed number for.
pub fn system_key(chord: &Chord) -> Option<SystemKey> {
    let native = chord.native(false);
    // The key itself may be a hyphen.
    let split = native[..native.len() - 1].rfind('-');
    let (held, key) = split.map_or(("", &*native), |at| (&native[..at], &native[at + 1..]));
    let modifiers = held.split('-').map(|name| match name {
        "alt" => 0x1,
        "ctrl" => 0x2,
        "shift" => 0x4,
        "cmd" => 0x8,
        _ => 0,
    });
    let bytes = key.as_bytes();
    let function = key.strip_prefix('f').and_then(|n| n.parse::<u32>().ok());
    let key = match key {
        _ if bytes.len() == 1 && bytes[0].is_ascii_alphanumeric() => {
            u32::from(bytes[0].to_ascii_uppercase())
        }
        // Windows keeps F12 for debuggers, and says so by refusing it.
        _ if function.is_some_and(|n| (1..=12).contains(&n)) => 0x6f + function?,
        "backspace" => 0x08,
        "tab" => 0x09,
        "enter" => 0x0d,
        "escape" => 0x1b,
        "space" => 0x20,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "end" => 0x23,
        "home" => 0x24,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "insert" => 0x2d,
        "delete" => 0x2e,
        ";" => 0xba,
        "=" => 0xbb,
        "," => 0xbc,
        "-" => 0xbd,
        "." => 0xbe,
        "/" => 0xbf,
        "\u{60}" => 0xc0,
        "[" => 0xdb,
        "\\" => 0xdc,
        "]" => 0xdd,
        "'" => 0xde,
        _ => return None,
    };
    Some(SystemKey {
        modifiers: modifiers.sum(),
        key,
    })
}

/// Who tells Alera about the shortcut, so that one press acts once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeySource {
    /// Windows takes the key from every program, also from Alera.
    System,
    /// Another program has it. While Alera is in front, Alera takes it first.
    Watch,
    /// The ordinary key binding of the window.
    Binding,
    Nobody,
}

pub fn key_source(state: AnywhereState, in_front: bool) -> KeySource {
    match (state, in_front) {
        (AnywhereState::Working, _) => KeySource::System,
        (AnywhereState::Taken, true) => KeySource::Watch,
        (AnywhereState::Off | AnywhereState::Unsupported, true) => KeySource::Binding,
        (_, false) => KeySource::Nobody,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyStep {
    /// Not ours.
    Pass,
    Press,
    /// The key is still down.
    Repeat,
}

/// Follows the watched key from down to up.
#[derive(Debug, Clone, Copy)]
pub struct WatchedKey {
    pub key: SystemKey,
    held: bool,
}

impl WatchedKey {
    pub fn new(key: SystemKey) -> Self {
        Self { key, held: false }
    }

    pub fn step(&mut self, key: u32, down: bool, modifiers: u32, in_front: bool) -> KeyStep {
        if key != self.key.key {
            return KeyStep::Pass;
        }
        if !down {
            self.held = false;
            return KeyStep::Pass;
        }
        if self.held {
            return KeyStep::Repeat;
        }
        if modifiers != self.key.modifiers || !in_front {
            return KeyStep::Pass;
        }
        self.held = true;
        KeyStep::Press
    }
}

/// The one shortcut that Windows reports from any program.
pub trait SystemKeys {
    /// False when Windows refuses it, because another program has it.
    fn register(&mut self, key: SystemKey) -> bool;
    fn release(&mut self);
    /// Takes the key before any other program can. None stops it.
    fn watch(&mut self, key: Option<SystemKey>);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AnywhereState {
    #[default]
    Off,
    Working,
    /// Another program has it, maybe the other Alera app.
    Taken,
    Unsupported,
}

#[derive(Default)]
pub struct AnywhereShortcut<K> {
    keys: K,
    wanted: Option<Chord>,
    state: AnywhereState,
    in_front: bool,
    watched: Option<SystemKey>,
}

impl<K: SystemKeys> AnywhereShortcut<K> {
    pub fn keys(&self) -> &K {
        &self.keys
    }

    pub fn state(&self) -> AnywhereState {
        self.state
    }

    /// None when it was cleared.
    pub fn set(&mut self, chord: Option<Chord>) {
        if chord != self.wanted {
            self.wanted = chord;
            self.apply();
        }
    }

    /// Whether the user is in a window of Alera.
    pub fn set_in_front(&mut self, in_front: bool) {
        self.in_front = in_front;
        self.follow();
    }

    fn follow(&mut self) {
        let watches = key_source(self.state, self.in_front) == KeySource::Watch;
        let key = self.wanted.as_ref().filter(|_| watches).and_then(system_key);
        if key != self.watched {
            self.watched = key;
            self.keys.watch(key);
        }
    }

    /// Another program may have given it back meanwhile. True when it works
    /// now and did not before.
    pub fn retry(&mut self) -> bool {
        if self.state == AnywhereState::Taken {
            self.apply();
            return self.state != AnywhereState::Taken;
        }
        false
    }

    fn apply(&mut self) {
        if self.state == AnywhereState::Working {
            self.keys.release();
        }
        self.state = match self.wanted.as_ref().map(system_key) {
            None => AnywhereState::Off,
            Some(None) => AnywhereState::Unsupported,
            Some(Some(key)) if self.keys.register(key) => AnywhereState::Working,
            Some(Some(_)) => AnywhereState::Taken,
        };
        self.follow();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: Screen = Screen {
        area: [0, 0, 1920, 1040],
        scale: 1.,
    };
    const RIGHT: Screen = Screen {
        area: [1920, 0, 2560, 1400],
        scale: 1.5,
    };

    #[test]
    fn management_window_opens_first_at_the_right_edge_of_the_screen_of_alera() {
        let main = Some([2000, 100, 1200, 800]);
        assert_eq!(
            opening_place(None, main, &[LEFT, RIGHT]),
            [4480 - 630, 160, 630, 1080]
        );
        let small = Screen {
            area: [0, 0, 400, 600],
            scale: 1.,
        };
        assert_eq!(opening_place(None, None, &[small]), [0, 0, 400, 600]);
    }

    #[test]
    fn management_window_comes_back_into_view() {
        let kept = [1500, 60, 420, 720];
        assert_eq!(opening_place(Some(kept), None, &[LEFT]), kept);
        // The screen it was on is gone.
        let gone = Some([4000, 60, 420, 720]);
        assert_eq!(opening_place(gone, None, &[LEFT]), [1500, 60, 420, 720]);
        // The title is above the screen, so nobody could move it.
        let above = Some([100, -300, 420, 720]);
        assert_eq!(opening_place(above, None, &[LEFT]), [100, 0, 420, 720]);
        // Partly outside is the choice of the user.
        let partly = [1700, 800, 420, 720];
        assert_eq!(opening_place(Some(partly), None, &[LEFT]), partly);
    }

    #[test]
    fn management_window_choice_is_kept_and_a_broken_file_is_not_fatal() {
        let root = tempfile::tempdir().unwrap();
        assert_eq!(FloatingChoice::load(root.path()), FloatingChoice::default());
        let choice = FloatingChoice {
            floats: true,
            keep_on_top: false,
            place: Some([-20, 5, 420, 720]),
        };
        choice.save(root.path()).unwrap();
        assert_eq!(FloatingChoice::load(root.path()), choice);
        fs::write(root.path().join(FILE), "{").unwrap();
        assert_eq!(FloatingChoice::load(root.path()), FloatingChoice::default());
    }

    #[test]
    fn management_window_keys_open_raise_and_close() {
        use PanelMove::*;
        let shown = Shown::default();
        assert_eq!((shown.on_key(), shown.on_key_anywhere()), (ToggleDock, OpenWindow));
        let floats = Shown {
            floats: true,
            ..shown
        };
        assert_eq!((floats.on_key(), floats.on_button()), (OpenWindow, OpenWindow));
        // It is in the main window now, whatever it was before.
        let dock = Shown {
            dock: true,
            ..floats
        };
        assert_eq!((dock.on_key(), dock.on_key_anywhere()), (ToggleDock, OpenWindow));
        let behind = Shown {
            window: true,
            ..floats
        };
        assert_eq!((behind.on_key(), behind.on_key_anywhere()), (RaiseWindow, RaiseWindow));
        let used = Shown {
            keyboard: true,
            ..behind
        };
        assert_eq!((used.on_key(), used.on_key_anywhere()), (CloseWindow, CloseWindow));
        assert_eq!(used.on_button(), RaiseWindow);
    }

    #[test]
    fn management_shortcut_has_the_numbers_of_windows() {
        let key = |raw: &str| system_key(&Chord::parse(raw).unwrap()).map(|k| (k.modifiers, k.key));
        assert_eq!(key("Mod+Alt+M"), Some((3, 0x4d)));
        assert_eq!(key("Cmd+Shift+9"), Some((12, 0x39)));
        assert_eq!(key("F1"), Some((0, 0x70)));
        assert_eq!(key("Mod+F12"), Some((2, 0x7b)));
        assert_eq!(key("Mod+Minus"), Some((2, 0xbd)));
        assert_eq!(key("Alt+Space"), Some((1, 0x20)));
    }

    /// Never the real system.
    #[derive(Default)]
    struct FakeKeys {
        taken: bool,
        log: Vec<&'static str>,
    }

    impl SystemKeys for FakeKeys {
        fn register(&mut self, _: SystemKey) -> bool {
            self.log.push(if self.taken { "refused" } else { "registered" });
            !self.taken
        }
        fn release(&mut self) {
            self.log.push("released");
        }
        fn watch(&mut self, key: Option<SystemKey>) {
            self.log.push(if key.is_some() { "watched" } else { "unwatched" });
        }
    }

    #[test]
    fn management_shortcut_has_one_source_for_each_press() {
        use {AnywhereState as State, KeySource::*};
        let all = [State::Working, State::Taken, State::Off, State::Unsupported];
        assert_eq!(all.map(|state| key_source(state, true)), [System, Watch, Binding, Binding]);
        assert_eq!(all.map(|state| key_source(state, false)), [System, Nobody, Nobody, Nobody]);
    }

    #[test]
    fn management_shortcut_is_watched_only_in_front_while_another_program_has_it() {
        let mut shortcut = AnywhereShortcut::<FakeKeys>::default();
        shortcut.set_in_front(true);
        shortcut.keys.taken = true;
        shortcut.set(Chord::parse("Mod+Alt+M"));
        shortcut.set_in_front(false);
        shortcut.set_in_front(true);
        shortcut.keys.taken = false;
        assert!(shortcut.retry());
        shortcut.set(None);
        assert_eq!(
            shortcut.keys.log,
            ["refused", "watched", "unwatched", "watched", "registered", "unwatched", "released"]
        );
    }

    #[test]
    fn management_shortcut_acts_once_until_the_key_is_up() {
        use KeyStep::*;
        let key = system_key(&Chord::parse("Mod+Alt+M").unwrap()).unwrap();
        let mut watched = WatchedKey::new(key);
        assert_eq!(watched.step(0x4b, true, 3, true), Pass);
        assert_eq!(watched.step(0x4d, true, 2, true), Pass);
        assert_eq!(watched.step(0x4d, true, 3, false), Pass);
        assert_eq!(watched.step(0x4d, true, 3, true), Press);
        assert_eq!(watched.step(0x4d, true, 3, true), Repeat);
        // Letting go of Ctrl first must not type a letter.
        assert_eq!(watched.step(0x4d, true, 1, true), Repeat);
        assert_eq!(watched.step(0x4d, false, 0, true), Pass);
        assert_eq!(watched.step(0x4d, true, 3, true), Press);
    }

    #[test]
    fn management_shortcut_is_held_once_and_tried_again_when_it_was_taken() {
        let mut shortcut = AnywhereShortcut::<FakeKeys>::default();
        shortcut.keys.taken = true;
        shortcut.set(Chord::parse("Mod+Alt+M"));
        shortcut.set(Chord::parse("Mod+Alt+M"));
        assert_eq!(shortcut.state(), AnywhereState::Taken);
        assert!(!shortcut.retry());
        shortcut.keys.taken = false;
        assert!(shortcut.retry());
        assert!(!shortcut.retry());
        assert_eq!(shortcut.state(), AnywhereState::Working);
        shortcut.set(Chord::parse("Mod+Alt+K"));
        shortcut.set(None);
        assert_eq!(shortcut.state(), AnywhereState::Off);
        assert_eq!(
            shortcut.keys.log,
            ["refused", "refused", "registered", "released", "registered", "released"]
        );
    }
}
