use std::io::Write;
use std::path::{Path, PathBuf};

const MANAGED_FILE_MARKER: &str = "ALERA_AGENT_STATUS_MANAGED_FILE";

pub(super) fn install_opencode_plugin() -> anyhow::Result<()> {
    install_plugin(
        env_path("OPENCODE_CONFIG_DIR").unwrap_or(home_dir()?.join(".config/opencode")),
        "plugins/alera-agent-status.js",
        OPENCODE_PLUGIN,
    )
}

pub(super) fn install_opencode2_plugin() -> anyhow::Result<()> {
    // Same config root as v1; a distinct filename keeps both plugins loadable.
    install_plugin(
        env_path("OPENCODE_CONFIG_DIR").unwrap_or(home_dir()?.join(".config/opencode")),
        "plugins/alera-agent-status-v2.js",
        OPENCODE2_PLUGIN,
    )
}

pub(super) fn install_pi_plugin() -> anyhow::Result<()> {
    install_plugin(
        env_path("PI_CODING_AGENT_DIR").unwrap_or(home_dir()?.join(".pi/agent")),
        "extensions/alera-agent-status.ts",
        PI_PLUGIN,
    )
}

pub(super) fn install_amp_plugin() -> anyhow::Result<()> {
    install_plugin(
        env_path("AMP_CONFIG_DIR").unwrap_or(home_dir()?.join(".config/amp")),
        "plugins/alera-agent-status.ts",
        AMP_PLUGIN,
    )
}

fn install_plugin(root: PathBuf, relative: &str, contents: &str) -> anyhow::Result<()> {
    let path = root.join(relative);
    let previous = read_managed_plugin(&path)?;
    if previous.as_deref() == Some(contents) {
        return Ok(());
    }
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("Missing plugin parent directory"))?;
    std::fs::create_dir_all(parent)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    temp.write_all(contents.as_bytes())?;
    temp.flush()?;
    // Publish a complete script. Do not overwrite an unrelated file that
    // appeared after the initial check, and do not follow a file symlink.
    match previous {
        None => {
            temp.persist_noclobber(&path)?;
        }
        Some(previous) => {
            if read_managed_plugin(&path)?.as_deref() != Some(previous.as_str()) {
                anyhow::bail!("Managed plugin changed during update: {}", path.display());
            }
            temp.persist(&path)?;
        }
    }
    Ok(())
}

fn read_managed_plugin(path: &Path) -> anyhow::Result<Option<String>> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_file() => {
            let existing = std::fs::read_to_string(path)?;
            if !existing.contains(MANAGED_FILE_MARKER) {
                anyhow::bail!(
                    "Refusing to overwrite a non-Alera plugin: {}",
                    path.display()
                );
            }
            Ok(Some(existing))
        }
        Ok(_) => anyhow::bail!(
            "Refusing to replace a non-regular plugin file: {}",
            path.display()
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn home_dir() -> anyhow::Result<PathBuf> {
    crate::user_home::home_dir().ok_or_else(|| anyhow::anyhow!("Could not resolve the user home directory."))
}

fn env_path(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

const OPENCODE_PLUGIN: &str = include_str!("integration_plugins/opencode.js");
const OPENCODE2_PLUGIN: &str = include_str!("integration_plugins/opencode2.js");
const PI_PLUGIN: &str = include_str!("integration_plugins/pi.ts");
const AMP_PLUGIN: &str = include_str!("integration_plugins/amp.ts");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn managed_plugin_install_preserves_user_files_and_skips_identical_rewrites() {
        let root = tempfile::tempdir().unwrap();
        let relative = "plugins/alera-agent-status.js";
        let path = root.path().join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "export default { id: 'user' };\n").unwrap();
        assert!(install_plugin(root.path().to_owned(), relative, OPENCODE_PLUGIN).is_err());
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "export default { id: 'user' };\n"
        );
        std::fs::write(&path, "// ALERA_AGENT_STATUS_MANAGED_FILE\n// old\n").unwrap();
        install_plugin(root.path().to_owned(), relative, OPENCODE_PLUGIN).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), OPENCODE_PLUGIN);
        let modified = path.metadata().unwrap().modified().unwrap();
        install_plugin(root.path().to_owned(), relative, OPENCODE_PLUGIN).unwrap();
        assert_eq!(path.metadata().unwrap().modified().unwrap(), modified);
        let names: Vec<_> = path
            .parent()
            .unwrap()
            .read_dir()
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, [path.file_name().unwrap()]);
    }

    #[test]
    fn missing_plugin_is_created_and_directory_collision_is_not_modified() {
        let root = tempfile::tempdir().unwrap();
        let relative = "plugins/alera-agent-status-v2.js";
        install_plugin(root.path().to_owned(), relative, OPENCODE2_PLUGIN).unwrap();
        let path = root.path().join(relative);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), OPENCODE2_PLUGIN);
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert!(install_plugin(root.path().to_owned(), relative, OPENCODE2_PLUGIN).is_err());
        assert!(path.is_dir());
    }

    #[cfg(unix)]
    #[test]
    fn managed_plugin_symlinks_are_never_replaced_or_followed() {
        let root = tempfile::tempdir().unwrap();
        let target = root.path().join("target.js");
        std::fs::write(&target, "// ALERA_AGENT_STATUS_MANAGED_FILE\n").unwrap();
        let link = root.path().join("alera-agent-status.js");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(install_plugin(
            root.path().to_owned(),
            "alera-agent-status.js",
            OPENCODE_PLUGIN
        )
        .is_err());
        assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
        assert_eq!(
            std::fs::read_to_string(target).unwrap(),
            "// ALERA_AGENT_STATUS_MANAGED_FILE\n"
        );
    }

    #[test]
    fn completion_plugins_use_bounded_retry_backoff() {
        for plugin in [OPENCODE_PLUGIN, OPENCODE2_PLUGIN, PI_PLUGIN, AMP_PLUGIN] {
            assert!(plugin.contains("setTimeout(resolve, 50 * (attempt + 1))"));
        }
    }
}
