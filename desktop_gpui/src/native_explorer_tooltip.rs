use std::path::Path;

pub(super) fn file_tooltip(
    label: &str,
    path: &Path,
    is_directory: bool,
    modified_label: &str,
) -> String {
    if is_directory {
        return label.to_owned();
    }
    // This is called by the tooltip builder, not by the virtual list renderer.
    let Ok(modified) = std::fs::metadata(path).and_then(|entry| entry.modified()) else {
        return label.to_owned();
    };
    let modified = chrono::DateTime::<chrono::Local>::from(modified);
    format!(
        "{label}\n{modified_label}: {}",
        modified.format("%Y-%m-%d %H:%M:%S")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn reads_current_file_mtime_and_preserves_label() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("updated.txt");
        let file = std::fs::File::create(&path).unwrap();
        for seconds in [1_700_000_000, 1_800_000_000] {
            let modified = UNIX_EPOCH + Duration::from_secs(seconds);
            file.set_modified(modified).unwrap();
            let expected = chrono::DateTime::<chrono::Local>::from(modified);
            assert_eq!(
                file_tooltip("updated.txt", &path, false, "Last Modified"),
                format!(
                    "updated.txt\nLast Modified: {}",
                    expected.format("%Y-%m-%d %H:%M:%S")
                )
            );
        }
    }

    #[test]
    fn directories_and_missing_files_keep_the_original_label() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            file_tooltip("folder", dir.path(), true, "Last Modified"),
            "folder"
        );
        assert_eq!(
            file_tooltip(
                "missing.txt",
                &dir.path().join("missing.txt"),
                false,
                "Last Modified"
            ),
            "missing.txt"
        );
    }
}
