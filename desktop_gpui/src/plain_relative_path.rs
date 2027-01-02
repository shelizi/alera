//! A path that only names what lies below a folder: no root, drive, `.` at the
//! start or `..`. Callers with further limits keep their own check.

use std::path::{Component, Path};

pub fn is_plain_relative_path(path: &Path) -> bool {
    !path.as_os_str().is_empty() && path.components().all(|part| matches!(part, Component::Normal(_)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_as_the_three_copies_did() {
        for path in [
            "", "a", "a/b.rs", "a/./b", "./a", "..", "a/..", "../a", "/a", "C:/a", "C:a",
            "\\\\server\\share", "a\\b", "中文/檔案",
        ] {
            let path = Path::new(path);
            let before = !path.as_os_str().is_empty()
                && path.components().all(|part| matches!(part, Component::Normal(_)));
            assert_eq!(is_plain_relative_path(path), before, "{path:?}");
        }
    }
}
