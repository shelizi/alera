//! Files and pictures that go with a composed prompt, and the text the Agent
//! receives for them, as Classic's `terminal_composer_submission.dart` builds it.
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComposerAttachment {
    pub id: u64,
    pub path: PathBuf,
    pub image: bool,
}

pub fn is_image_path(path: &Path) -> bool {
    path.extension().and_then(|extension| extension.to_str()).is_some_and(|extension| {
        ["gif", "jpeg", "jpg", "png", "webp"].iter().any(|known| extension.eq_ignore_ascii_case(known))
    })
}

impl ComposerAttachment {
    pub fn new(id: u64, path: PathBuf) -> Self {
        let image = is_image_path(&path);
        Self { id, path, image }
    }

    /// None when the path has no name of its own, such as a drive root.
    pub fn name(&self) -> Option<String> {
        self.path.file_name().map(|name| name.to_string_lossy().into_owned())
    }
}

/// An escape sequence hidden in a file name must not reach the terminal.
fn submission_path(path: &Path, workspace: &Path) -> String {
    let shown = path.strip_prefix(workspace).ok()
        .filter(|relative| !relative.as_os_str().is_empty()).unwrap_or(path);
    shown.to_string_lossy().replace('\u{1b}', "\u{241b}")
}

pub fn composer_submission(prompt: &str, attachments: &[ComposerAttachment], workspace: &Path) -> String {
    let mut sections = Vec::new();
    for (title, image) in [("Attached images:", true), ("Attached files:", false)] {
        let paths = attachments.iter().filter(|attachment| attachment.image == image)
            .map(|attachment| submission_path(&attachment.path, workspace)).collect::<Vec<_>>();
        if !paths.is_empty() {
            sections.push(title.to_owned());
            sections.extend(paths);
        }
    }
    if sections.is_empty() {
        return prompt.to_owned();
    }
    let sections = sections.join("\n");
    if prompt.trim().is_empty() { sections } else { format!("{prompt}\n\n{sections}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attachments(paths: &[PathBuf]) -> Vec<ComposerAttachment> {
        paths.iter().enumerate().map(|(id, path)| ComposerAttachment::new(id as u64, path.clone())).collect()
    }

    #[test]
    fn pictures_come_first_and_workspace_paths_are_relative() {
        let root = Path::new("work");
        let files = attachments(&[root.join("notes.txt"), PathBuf::from("other/Shot.PNG"), root.join("a.webp")]);
        let relative = "a.webp";
        assert_eq!(
            composer_submission("Look", &files, root),
            format!("Look\n\nAttached images:\nother/Shot.PNG\n{relative}\nAttached files:\nnotes.txt"),
        );
    }

    #[test]
    fn a_blank_prompt_sends_only_the_sections() {
        let files = attachments(&[PathBuf::from("notes.txt")]);
        assert_eq!(composer_submission(" \n", &files, Path::new("work")), "Attached files:\nnotes.txt");
        assert_eq!(composer_submission("Hi", &[], Path::new("work")), "Hi");
    }

    #[test]
    fn an_escape_in_a_file_name_cannot_reach_the_terminal() {
        let files = attachments(&[PathBuf::from("a\u{1b}[31m.txt")]);
        let text = composer_submission("", &files, Path::new("work"));
        assert!(!text.contains('\u{1b}') && text.contains("a\u{241b}[31m.txt"));
    }

    #[test]
    fn only_pictures_an_agent_reads_count_as_images() {
        assert!(is_image_path(Path::new("x.JPEG")));
        assert!(!is_image_path(Path::new("x.svg")) && !is_image_path(Path::new("png")));
    }
}
