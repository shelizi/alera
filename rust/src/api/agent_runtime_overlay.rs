use sha2::{Digest, Sha256};
use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

const MAX_WARNINGS: usize = 64;
/// Beside the overlays, earlier versions kept one file per overlay here.
const OVERLAY_REUSE_DIRECTORY: &str = ".alera-overlay-reuse";

#[derive(Clone, Debug)]
pub struct AgentRuntimeOverlayCleanupTarget {
    pub overlay_root: String,
    pub overlay_path: String,
}

#[derive(Clone, Debug, Default)]
pub struct AgentRuntimeOverlayCleanupResult {
    pub removed_count: u64,
    pub warnings: Vec<String>,
}

pub fn clear_agent_runtime_overlays(
    targets: Vec<AgentRuntimeOverlayCleanupTarget>,
) -> Result<AgentRuntimeOverlayCleanupResult, String> {
    let mut result = AgentRuntimeOverlayCleanupResult::default();
    for target in targets {
        let overlay_root = Path::new(&target.overlay_root);
        let overlay_path = Path::new(&target.overlay_path);
        match safe_remove_overlay(overlay_path, overlay_root) {
            Ok(removed) => {
                result.removed_count += removed;
                if let Err(error) = remove_overlay_reuse_manifest(overlay_root, overlay_path) {
                    push_warning(
                        &mut result.warnings,
                        format!(
                            "failed to clear reuse state for {}: {error}",
                            target.overlay_path
                        ),
                    );
                }
            }
            Err(error) => push_warning(
                &mut result.warnings,
                format!("failed to clear {}: {error}", target.overlay_path),
            ),
        }
    }
    Ok(result)
}

fn overlay_reuse_manifest_path(
    overlay_root: &Path,
    overlay_path: &Path,
) -> Result<PathBuf, String> {
    let root = normalize_absolute(overlay_root)?;
    let target = normalize_absolute(overlay_path)?;
    ensure_strict_descendant(&target, &root, "overlay path")?;
    let relative = target.strip_prefix(&root).map_err(|_| {
        format!(
            "overlay path {} is not under {}",
            target.display(),
            root.display()
        )
    })?;
    let mut key_hasher = Sha256::new();
    hash_path(&mut key_hasher, relative);
    let key = finalize_sha256_hex(key_hasher);
    Ok(root
        .join(OVERLAY_REUSE_DIRECTORY)
        .join(format!("{key}.json")))
}

fn remove_overlay_reuse_manifest(overlay_root: &Path, overlay_path: &Path) -> Result<(), String> {
    let path = overlay_reuse_manifest_path(overlay_root, overlay_path)?;
    match fs::remove_file(&path) {
        Ok(()) => {
            if let Some(parent) = path.parent() {
                let _ = fs::remove_dir(parent);
            }
            Ok(())
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("failed to remove {}: {error}", path.display())),
    }
}

fn hash_path(hasher: &mut Sha256, path: &Path) {
    hash_bytes(hasher, path.to_string_lossy().as_bytes());
}

fn hash_bytes(hasher: &mut Sha256, value: &[u8]) {
    hash_u64(hasher, value.len() as u64);
    hasher.update(value);
}

fn hash_u64(hasher: &mut Sha256, value: u64) {
    hasher.update(value.to_le_bytes());
}

fn finalize_sha256_hex(hasher: Sha256) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let digest = hasher.finalize();
    let mut output = String::with_capacity(digest.len() * 2);
    for byte in digest {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}

fn read_directory_entries(path: &Path) -> Result<Vec<fs::DirEntry>, String> {
    let mut entries = fs::read_dir(path)
        .map_err(|error| format!("failed to list {}: {error}", path.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
    entries.sort_by_key(|entry| entry.file_name());
    Ok(entries)
}

fn safe_remove_overlay(overlay_path: &Path, overlay_root: &Path) -> Result<u64, String> {
    let root = normalize_absolute(overlay_root)?;
    let target = normalize_absolute(overlay_path)?;
    ensure_strict_descendant(&target, &root, "overlay path")?;
    remove_tree_counted(&target)
}

fn remove_tree_counted(path: &Path) -> Result<u64, String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(format!("failed to stat {}: {error}", path.display())),
    };
    let file_type = metadata.file_type();
    if file_type.is_symlink() || file_type.is_file() {
        remove_file_or_link(path)?;
        return Ok(1);
    }
    if file_type.is_dir() {
        let mut count = 1;
        for entry in read_directory_entries(path)? {
            count += remove_tree_counted(&entry.path())?;
        }
        fs::remove_dir(path)
            .map_err(|error| format!("failed to remove directory {}: {error}", path.display()))?;
        return Ok(count);
    }
    remove_file_or_link(path)?;
    Ok(1)
}

fn remove_file_or_link(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(file_error) => fs::remove_dir(path).map_err(|dir_error| {
            format!(
                "failed to remove {} as file ({file_error}) or directory ({dir_error})",
                path.display()
            )
        }),
    }
}

fn normalize_absolute(path: &Path) -> Result<PathBuf, String> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|error| format!("failed to resolve current directory: {error}"))?
            .join(path)
    };
    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    Ok(normalized)
}

fn ensure_strict_descendant(path: &Path, root: &Path, label: &str) -> Result<(), String> {
    let path_components = comparable_components(path);
    let root_components = comparable_components(root);
    if path_components.len() <= root_components.len()
        || !path_components
            .iter()
            .zip(&root_components)
            .all(|(left, right)| components_equal(left, right))
    {
        return Err(format!(
            "{label} must be strictly contained by root: {} not under {}",
            path.display(),
            root.display()
        ));
    }
    Ok(())
}

fn comparable_components(path: &Path) -> Vec<OsString> {
    path.components()
        .map(|component| component.as_os_str().to_os_string())
        .collect()
}

#[cfg(windows)]
fn components_equal(left: &OsString, right: &OsString) -> bool {
    left.to_string_lossy()
        .eq_ignore_ascii_case(&right.to_string_lossy())
}

#[cfg(not(windows))]
fn components_equal(left: &OsString, right: &OsString) -> bool {
    left == right
}

fn push_warning(warnings: &mut Vec<String>, warning: String) {
    if warnings.len() < MAX_WARNINGS {
        warnings.push(warning);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(overlay_root: &Path, overlay: &Path) -> AgentRuntimeOverlayCleanupTarget {
        AgentRuntimeOverlayCleanupTarget {
            overlay_root: overlay_root.to_string_lossy().into_owned(),
            overlay_path: overlay.to_string_lossy().into_owned(),
        }
    }

    #[test]
    fn clear_overlays_removes_only_strict_descendants() {
        let root = tempfile::tempdir().unwrap();
        let overlay_root = root.path().join("overlays");
        let overlay = overlay_root.join("session");
        fs::create_dir_all(&overlay).unwrap();
        fs::write(overlay.join("value.txt"), "value").unwrap();
        let protected = root.path().join("protected.txt");
        fs::write(&protected, "keep").unwrap();

        let result = clear_agent_runtime_overlays(vec![AgentRuntimeOverlayCleanupTarget {
            overlay_root: overlay_root.to_string_lossy().into_owned(),
            overlay_path: overlay.to_string_lossy().into_owned(),
        }])
        .unwrap();

        assert!(result.removed_count >= 2);
        assert!(!overlay.exists());
        assert_eq!(fs::read_to_string(protected).unwrap(), "keep");
    }

    #[test]
    fn an_overlay_outside_its_root_is_kept_and_reported() {
        let root = tempfile::tempdir().unwrap();
        let overlay_root = root.path().join("overlays");
        let outside = root.path().join("outside");
        fs::create_dir_all(&outside).unwrap();

        let result = clear_agent_runtime_overlays(vec![target(&overlay_root, &outside)]).unwrap();

        assert_eq!(result.removed_count, 0);
        assert_eq!(result.warnings.len(), 1);
        assert!(outside.exists());
    }

    #[test]
    fn the_reuse_state_of_a_cleared_overlay_goes_too() {
        let root = tempfile::tempdir().unwrap();
        let overlay_root = root.path().join("overlays");
        let overlay = overlay_root.join("session");
        fs::create_dir_all(&overlay).unwrap();
        let manifest = overlay_reuse_manifest_path(&overlay_root, &overlay).unwrap();
        fs::create_dir_all(manifest.parent().unwrap()).unwrap();
        fs::write(&manifest, "{}").unwrap();

        clear_agent_runtime_overlays(vec![target(&overlay_root, &overlay)]).unwrap();

        assert!(!overlay.exists());
        assert!(!manifest.parent().unwrap().exists());
    }

    /// The links lead to the settings of the user.
    #[test]
    fn what_a_link_in_an_overlay_points_to_is_kept() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source.json");
        fs::write(&source, "user settings").unwrap();
        let overlay_root = root.path().join("overlays");
        let overlay = overlay_root.join("session");
        fs::create_dir_all(&overlay).unwrap();
        // Windows allows links only to some users.
        if create_test_symlink(&source, &overlay.join("settings.json")).is_err() {
            return;
        }

        clear_agent_runtime_overlays(vec![target(&overlay_root, &overlay)]).unwrap();

        assert!(!overlay.exists());
        assert_eq!(fs::read_to_string(source).unwrap(), "user settings");
    }

    #[cfg(windows)]
    #[test]
    fn containment_is_case_insensitive_on_windows() {
        let root = PathBuf::from(r"C:\Users\Test\Overlay");
        let child = PathBuf::from(r"c:\users\test\overlay\session");
        assert!(ensure_strict_descendant(&child, &root, "overlay path").is_ok());
    }

    fn create_test_symlink(target: &Path, link: &Path) -> Result<(), String> {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(target, link).map_err(|error| error.to_string())
        }
        #[cfg(windows)]
        {
            std::os::windows::fs::symlink_file(target, link).map_err(|error| error.to_string())
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = (target, link);
            Err("unsupported".into())
        }
    }
}
