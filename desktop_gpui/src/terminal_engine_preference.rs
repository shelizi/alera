//! Separate Native-only file: old executables can still read their original
//! settings JSON when rolling back. Never shared with Classic or Host MCP.
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TerminalEnginePreference {
    #[default]
    Automatic,
    Ghostty,
    Alacritty,
}

impl TerminalEnginePreference {
    pub const ALL: [Self; 3] = [Self::Automatic, Self::Ghostty, Self::Alacritty];

    pub fn label(self) -> &'static str {
        match self {
            Self::Automatic => "Automatic",
            Self::Ghostty => "Ghostty",
            Self::Alacritty => "Alacritty",
        }
    }

    fn serialized(self) -> &'static str {
        match self {
            Self::Automatic => "automatic\n",
            Self::Ghostty => "ghostty\n",
            Self::Alacritty => "alacritty\n",
        }
    }
}

pub const TERMINAL_ENGINE_FILENAME: &str = "native-terminal-engine-v1.txt";

#[derive(Clone, Debug)]
pub struct TerminalEngineStore {
    path: PathBuf,
}

struct EngineFileLock {
    path: PathBuf,
    file: Option<File>,
}

impl Drop for EngineFileLock {
    fn drop(&mut self) {
        drop(self.file.take());
        let _ = fs::remove_file(&self.path);
    }
}

impl TerminalEngineStore {
    pub fn new(state_dir: &Path) -> Self {
        Self { path: state_dir.join(TERMINAL_ENGINE_FILENAME) }
    }

    pub fn read(&self) -> io::Result<TerminalEnginePreference> {
        let file = match File::open(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound =>
                return Ok(TerminalEnginePreference::Automatic),
            Err(error) => return Err(error),
        };
        let mut text = String::new();
        file.take(32).read_to_string(&mut text)?;
        match text.as_str() {
            "automatic\n" => Ok(TerminalEnginePreference::Automatic),
            "ghostty\n" => Ok(TerminalEnginePreference::Ghostty),
            "alacritty\n" => Ok(TerminalEnginePreference::Alacritty),
            _ => Err(io::Error::new(io::ErrorKind::InvalidData, "Invalid Native terminal engine preference")),
        }
    }

    pub fn compare_and_set(
        &self, expected: TerminalEnginePreference, next: TerminalEnginePreference,
    ) -> io::Result<TerminalEnginePreference> {
        let parent = self.path.parent().ok_or_else(|| io::Error::other("Missing Native state directory"))?;
        fs::create_dir_all(parent)?;
        let path = self.path.with_extension("txt.lock");
        let file = OpenOptions::new().write(true).create_new(true).open(&path)?;
        let _lock = EngineFileLock { path, file: Some(file) };
        if self.read()? != expected {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, "Native terminal engine preference changed"));
        }
        if expected == next { return Ok(next); }
        let tick = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let temp = self.path.with_extension(format!("txt.tmp-{}-{tick}", std::process::id()));
        let result = (|| {
            let mut file = OpenOptions::new().write(true).create_new(true).open(&temp)?;
            file.write_all(next.serialized().as_bytes())?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temp, &self.path)
        })();
        if result.is_err() { let _ = fs::remove_file(&temp); }
        result?;
        let readback = self.read()?;
        if readback != next { return Err(io::Error::other("Native terminal engine readback mismatch")); }
        Ok(readback)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TerminalEnginePreference::*;

    struct TestState(PathBuf);
    impl TestState {
        fn new() -> Self {
            use std::sync::atomic::{AtomicU64, Ordering};
            static SERIAL: AtomicU64 = AtomicU64::new(0);
            let tick = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
            let path = std::env::temp_dir().join(format!("alera-engine-{}-{tick}-{}", std::process::id(), SERIAL.fetch_add(1, Ordering::Relaxed)));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for TestState {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    #[test]
    fn store_roundtrips_with_cas_without_touching_legacy_settings() {
        let state = TestState::new();
        let legacy = state.0.join("native-settings-v1.json");
        fs::write(&legacy, b"legacy fixture").unwrap();
        let store = TerminalEngineStore::new(&state.0);
        assert_eq!(store.read().unwrap(), Automatic);
        assert!(!state.0.join(TERMINAL_ENGINE_FILENAME).exists());
        assert_eq!(store.compare_and_set(Automatic, Alacritty).unwrap(), Alacritty);
        assert!(store.compare_and_set(Automatic, Ghostty).is_err());
        let reopened = TerminalEngineStore::new(&state.0);
        assert_eq!(reopened.read().unwrap(), Alacritty);
        reopened.compare_and_set(Alacritty, Ghostty).unwrap();
        reopened.compare_and_set(Ghostty, Automatic).unwrap();
        assert_eq!(store.read().unwrap(), Automatic);
        assert_eq!(fs::read(legacy).unwrap(), b"legacy fixture");
        assert!(!state.0.join(TERMINAL_ENGINE_FILENAME).with_extension("txt.lock").exists());
    }

    #[test]
    fn malformed_preference_and_existing_lock_refuse_writes() {
        let state = TestState::new();
        let store = TerminalEngineStore::new(&state.0);
        let path = state.0.join(TERMINAL_ENGINE_FILENAME);
        for invalid in [b"ghostty".as_slice(), b"unknown\n", b"ghostty\nextra", &[0xff], &[b'x'; 80]] {
            fs::write(&path, invalid).unwrap();
            assert!(store.read().is_err());
            assert!(store.compare_and_set(Automatic, Alacritty).is_err());
            assert_eq!(fs::read(&path).unwrap(), invalid);
        }
        fs::write(&path, b"automatic\n").unwrap();
        let lock = path.with_extension("txt.lock");
        fs::write(&lock, b"other writer").unwrap();
        assert!(store.compare_and_set(Automatic, Ghostty).is_err());
        assert_eq!(fs::read(&lock).unwrap(), b"other writer");
        assert_eq!(store.read().unwrap(), Automatic);
    }

    #[test]
    fn repeated_choice_is_a_no_op_and_new_store_is_private() {
        let state = TestState::new();
        let other = TestState::new();
        let store = TerminalEngineStore::new(&state.0);
        assert_eq!(store.compare_and_set(Automatic, Automatic).unwrap(), Automatic);
        assert!(!state.0.join(TERMINAL_ENGINE_FILENAME).exists());
        store.compare_and_set(Automatic, Ghostty).unwrap();
        assert_eq!(TerminalEngineStore::new(&other.0).read().unwrap(), Automatic);
    }
}
