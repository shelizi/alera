//! Paths of saved native conversations, in one spelling that can be compared.
//!
//! `dunce` keeps a path over `MAX_PATH` in the Windows `\\?\` form. Grok names
//! a conversation folder after the percent-encoded project path, so a deep
//! project passes that length and its parts no longer compared equal.

use std::borrow::Cow;
use std::path::{Component, Path, PathBuf, Prefix};

/// Drops the verbatim prefix when length is the only reason `dunce` kept it.
/// The standard library adds it again when it opens such a path.
pub(super) fn plain_path(path: &Path) -> Cow<'_, Path> {
    let path = dunce::simplified(path);
    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return Cow::Borrowed(path);
    };
    let Prefix::VerbatimDisk(drive) = prefix.kind() else {
        return Cow::Borrowed(path);
    };
    let mut plain = PathBuf::from(format!("{}:\\", drive as char));
    for component in components {
        match component {
            Component::RootDir => {}
            Component::Normal(name) => {
                // A reserved name or a trailing dot means another file without
                // the prefix, so such a path keeps it.
                let alone = Path::new(r"\\?\C:\").join(name);
                if dunce::simplified(&alone) == alone {
                    return Cow::Borrowed(path);
                }
                plain.push(name);
            }
            _ => return Cow::Borrowed(path),
        }
    }
    Cow::Owned(plain)
}

pub(super) fn canonical_path(path: impl AsRef<Path>) -> std::io::Result<PathBuf> {
    dunce::canonicalize(path).map(|path| plain_path(&path).into_owned())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn only_length_is_reason_to_drop_the_verbatim_prefix() {
        let long = "a".repeat(120);
        let plain = format!(r"C:\{long}\{long}\{long}");
        assert_eq!(
            plain_path(Path::new(&format!(r"\\?\{plain}"))),
            Path::new(&plain)
        );
        assert_eq!(plain_path(Path::new(&plain)), Path::new(&plain));
        for kept in [
            format!(r"\\?\{plain}\con"),
            format!(r"\\?\{plain}\dot."),
            format!(r"\\?\UNC\server\share\{long}\{long}\{long}"),
        ] {
            assert_eq!(plain_path(Path::new(&kept)), Path::new(&kept));
        }
    }

    #[test]
    fn a_canonical_long_path_still_opens() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("b".repeat(120)).join("c".repeat(120));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("updates.jsonl");
        std::fs::write(&file, "text").unwrap();
        let canonical = canonical_path(&file).unwrap();
        assert!(!canonical.to_string_lossy().starts_with(r"\\?\"));
        assert_eq!(std::fs::read_to_string(&canonical).unwrap(), "text");
        assert_eq!(canonical_path(&canonical).unwrap(), canonical);
    }
}
