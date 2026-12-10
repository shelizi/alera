//! Startup engine choice, independent of the native DLL and GPUI.
//! Only a fresh authoritative Host snapshot may start the chosen engine.
use std::ffi::OsStr;
use crate::terminal_engine_preference::TerminalEnginePreference;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GhosttyBackendPolicy {
    Alacritty,
    Mirror,
    Visible,
}

impl GhosttyBackendPolicy {
    pub(crate) fn resolve(
        default_visible: bool,
        visible: Option<&OsStr>,
        mirror: Option<&OsStr>,
    ) -> Self {
        // An explicit visible flag always wins. Only exactly "1" opts in;
        // "0", invalid strings and non-Unicode input fail closed.
        if visible == Some(OsStr::new("1")) {
            return Self::Visible;
        }
        if mirror == Some(OsStr::new("1")) {
            return Self::Mirror;
        }
        // Any explicit non-enabled flag disables the candidate default.
        if visible.is_some() || mirror.is_some() {
            return Self::Alacritty;
        }
        if default_visible {
            Self::Visible
        } else {
            Self::Alacritty
        }
    }

    pub(crate) fn from_environment() -> Self {
        Self::from_preference(TerminalEnginePreference::Automatic)
    }

    pub fn ghostty_available() -> bool {
        cfg!(feature = "ghostty-vt-experiment")
    }

    pub fn environment_override_active() -> bool {
        std::env::var_os("ALERA_GPUI_GHOSTTY_VISIBLE").is_some()
            || std::env::var_os("ALERA_GPUI_GHOSTTY_MIRROR").is_some()
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Visible => "Ghostty",
            Self::Alacritty => "Alacritty",
            Self::Mirror => "Alacritty (Ghostty mirror)",
        }
    }

    fn resolve_preference(
        available: bool, default_visible: bool, preference: TerminalEnginePreference,
        visible: Option<&OsStr>, mirror: Option<&OsStr>,
    ) -> Self {
        if !available { return Self::Alacritty; }
        if visible.is_some() || mirror.is_some() {
            return Self::resolve(default_visible, visible, mirror);
        }
        match preference {
            TerminalEnginePreference::Automatic => Self::resolve(default_visible, None, None),
            TerminalEnginePreference::Ghostty => Self::Visible,
            TerminalEnginePreference::Alacritty => Self::Alacritty,
        }
    }

    pub fn from_preference(preference: TerminalEnginePreference) -> Self {
        let visible = std::env::var_os("ALERA_GPUI_GHOSTTY_VISIBLE");
        let mirror = std::env::var_os("ALERA_GPUI_GHOSTTY_MIRROR");
        Self::resolve_preference(
            Self::ghostty_available(),
            cfg!(feature = "ghostty-vt-default-preview"),
            preference,
            visible.as_deref(),
            mirror.as_deref(),
        )
    }

    pub(crate) fn stream_enabled(self) -> bool {
        self != Self::Alacritty
    }

    pub(crate) fn visible_enabled(self) -> bool {
        self == Self::Visible
    }
}

#[cfg(test)]
mod tests {
    use super::GhosttyBackendPolicy::{self, *};
    use std::ffi::OsStr;

    fn resolve(default_visible: bool, visible: Option<&str>, mirror: Option<&str>) -> GhosttyBackendPolicy {
        GhosttyBackendPolicy::resolve(default_visible, visible.map(OsStr::new), mirror.map(OsStr::new))
    }

    #[test]
    fn ordinary_build_stays_on_alacritty() {
        assert_eq!(resolve(false, None, None), Alacritty);
    }

    #[test]
    fn persisted_preference_respects_feature_and_override_precedence() {
        use crate::terminal_engine_preference::TerminalEnginePreference as Preference;
        for default in [false, true] {
            for preference in Preference::ALL {
                let chosen = GhosttyBackendPolicy::resolve_preference(true, default, preference, None, None);
                let expected = match preference {
                    Preference::Automatic => resolve(default, None, None),
                    Preference::Alacritty => Alacritty,
                    Preference::Ghostty => Visible,
                };
                assert_eq!(chosen, expected);
                assert_eq!(GhosttyBackendPolicy::resolve_preference(false, default, preference, Some(OsStr::new("1")), None), Alacritty);
                assert_eq!(GhosttyBackendPolicy::resolve_preference(true, default, preference, Some(OsStr::new("0")), None), Alacritty);
                assert_eq!(GhosttyBackendPolicy::resolve_preference(true, default, preference, Some(OsStr::new("1")), None), Visible);
                assert_eq!(GhosttyBackendPolicy::resolve_preference(true, default, preference, None, Some(OsStr::new("1"))), Mirror);
            }
        }
    }

    #[test]
    fn candidate_build_defaults_to_visible() {
        assert_eq!(resolve(true, None, None), Visible);
    }

    #[test]
    fn explicit_visible_enables_both_engines() {
        for default in [false, true] {
            for mirror in [None, Some("0"), Some("1"), Some("invalid")] {
                let p = resolve(default, Some("1"), mirror);
                assert_eq!(p, Visible);
                assert!(p.stream_enabled() && p.visible_enabled());
            }
        }
    }

    #[test]
    fn explicit_off_reliably_disables_candidate_default() {
        for default in [false, true] {
            assert_eq!(resolve(default, Some("0"), None), Alacritty);
            assert_eq!(resolve(default, Some("0"), Some("0")), Alacritty);
            assert_eq!(resolve(default, None, Some("0")), Alacritty);
        }
    }

    #[test]
    fn explicit_shadow_mode_remains_available() {
        for default in [false, true] {
            for visible in [None, Some("0"), Some("invalid")] {
                let p = resolve(default, visible, Some("1"));
                assert_eq!(p, Mirror);
                assert!(p.stream_enabled() && !p.visible_enabled());
            }
        }
    }

    #[test]
    fn malformed_flags_do_not_activate_native_visible_backend() {
        for default in [false, true] {
            for flag in ["", "true", "01", " 1", "1 ", "enabled"] {
                assert_eq!(resolve(default, Some(flag), None), Alacritty);
                assert_eq!(resolve(default, None, Some(flag)), Alacritty);
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn non_unicode_flags_fail_closed() {
        use std::os::windows::ffi::OsStringExt;
        let invalid = std::ffi::OsString::from_wide(&[0xd800]);
        assert_eq!(GhosttyBackendPolicy::resolve(true, Some(&invalid), None), Alacritty);
        assert_eq!(GhosttyBackendPolicy::resolve(true, None, Some(&invalid)), Alacritty);
    }

    #[test]
    fn alacritty_does_not_start_native_mirror() {
        assert!(!Alacritty.stream_enabled());
        assert!(!Alacritty.visible_enabled());
    }
}
