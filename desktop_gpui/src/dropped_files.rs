//! What files dropped from the computer on the tabs or the editor open.
//! Same rules as Classic's `dropped_files.dart`.
use std::path::{Path, PathBuf};

/// One drop never opens more tabs than this.
pub const MAX_DROPPED_FILES: usize = 20;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct DroppedFilesPlan {
    /// Real paths, so a link that leads out of the project counts as outside.
    pub files: Vec<PathBuf>,
    pub folders: usize,
    pub missing: Vec<String>,
    pub over_limit: usize,
}

pub fn plan_dropped_files(paths: &[PathBuf]) -> DroppedFilesPlan {
    let mut plan = DroppedFilesPlan::default();
    for path in paths.iter().filter(|path| path.is_absolute()) {
        let Ok(real) = dunce::canonicalize(path) else {
            plan.missing.push(shown_name(path));
            continue;
        };
        if real.is_dir() {
            plan.folders += 1;
        } else if plan.files.contains(&real) {
            continue;
        } else if plan.files.len() == MAX_DROPPED_FILES {
            plan.over_limit += 1;
        } else {
            plan.files.push(real);
        }
    }
    plan
}

/// The folder a document is read from: the project, or the file's own folder
/// when it lies elsewhere, so nothing next to it in the tree is reachable.
pub fn document_root(project: &Path, file: &Path) -> PathBuf {
    if file.starts_with(project) {
        return project.to_path_buf();
    }
    file.parent().unwrap_or(project).to_path_buf()
}

pub fn shown_name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_files_folders_missing_and_too_many() {
        let temp = tempfile::tempdir().unwrap();
        let file = |name: &str| {
            let path = temp.path().join(name);
            std::fs::write(&path, name).unwrap();
            path
        };
        let mut paths = vec![temp.path().to_path_buf(), temp.path().join("gone.txt"), "relative.txt".into()];
        paths.extend((0..MAX_DROPPED_FILES + 3).map(|index| file(&format!("{index}.txt"))));
        paths.push(paths[3].clone());

        let plan = plan_dropped_files(&paths);

        assert_eq!(plan.files.len(), MAX_DROPPED_FILES);
        assert_eq!(shown_name(&plan.files[0]), "0.txt");
        assert_eq!((plan.folders, plan.over_limit), (1, 3));
        assert_eq!(plan.missing, ["gone.txt"]);
    }

    #[test]
    fn a_file_elsewhere_is_read_from_its_own_folder() {
        let project = Path::new("work").join("app");
        assert_eq!(document_root(&project, &project.join("src/a.rs")), project);
        let sibling = Path::new("work").join("app-copy");
        assert_eq!(document_root(&project, &sibling.join("a.rs")), sibling);
    }
}
