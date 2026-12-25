//! Device-local Agent preferences saved beside the other Native settings.
use super::*;

/// Classic shows the same field; a blank value goes back to auto-detection.
pub fn checked_git_bash(raw: &str) -> Result<Option<String>, &'static str> {
    let value = raw.trim();
    if value.is_empty() {
        return Ok(None);
    }
    let path = Path::new(value);
    let named = path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("git-bash.exe"));
    if value.len() > 1024 || value.contains(['\0', '\n', '\r']) || !path.is_absolute() || !named {
        return Err("Enter the full path to git-bash.exe.");
    }
    if !path.is_file() {
        return Err("git-bash.exe was not found at this path.");
    }
    Ok(Some(value.to_owned()))
}

impl NativeSettingsStore {
    pub fn compare_and_set_git_bash(
        &self,
        expected: Option<&str>,
        next: Option<&str>,
    ) -> io::Result<NativeSettings> {
        let next = checked_git_bash(next.unwrap_or_default())
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
        let _lock = self.lock()?;
        let mut settings = self.read()?;
        if settings.git_bash_executable_path.as_deref() != expected {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "Git Bash setting changed in another window; reopen settings",
            ));
        }
        settings.git_bash_executable_path = next;
        self.persist(&settings)?;
        self.read()
    }

    pub fn compare_and_set_agent_keep_awake(
        &self,
        expected: bool,
        next: bool,
    ) -> io::Result<NativeSettings> {
        let _lock = self.lock()?;
        let mut settings = self.read()?;
        if settings.keep_awake_while_agents_work != expected {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "Keep-awake preference changed in another window",
            ));
        }
        settings.keep_awake_while_agents_work = next;
        self.persist(&settings)?;
        self.read()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_bash_needs_the_real_executable_and_clears_when_blank() {
        let temp = tempfile::tempdir().unwrap();
        let store = NativeSettingsStore::new(temp.path());
        let path = temp.path().join("git-bash.exe");
        assert!(store.compare_and_set_git_bash(None, path.to_str()).is_err());
        fs::write(&path, "").unwrap();
        let saved = store.compare_and_set_git_bash(None, path.to_str()).unwrap();
        assert_eq!(saved.git_bash_executable_path.as_deref(), path.to_str());
        assert!(store.compare_and_set_git_bash(None, None).is_err());
        let cleared = store.compare_and_set_git_bash(path.to_str(), Some("  ")).unwrap();
        assert!(cleared.git_bash_executable_path.is_none());
        assert!(checked_git_bash("git-bash.exe").is_err());
    }

    #[test]
    fn agent_keep_awake_is_off_until_chosen() {
        let temp = tempfile::tempdir().unwrap();
        let store = NativeSettingsStore::new(temp.path());
        assert!(!store.read().unwrap().keep_awake_while_agents_work);
        assert!(store.compare_and_set_agent_keep_awake(false, true).unwrap().keep_awake_while_agents_work);
        assert!(store.compare_and_set_agent_keep_awake(false, true).is_err());
    }
}
