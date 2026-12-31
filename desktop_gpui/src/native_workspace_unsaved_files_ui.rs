//! Unsaved editor buffers across workspace switches.
//!
//! Like Classic, switching never asks to save first. Recovery drafts hold the
//! text while another workspace is shown, and returning reopens those files.
use super::*;
use alera_gpui_desktop::editor::UnsavedBelow;

/// Files with unsaved edits, by the workspace they were left in. The saved tab
/// layout may miss one that was opened before that layout finished restoring.
pub(super) type UnsavedWorkspaceFiles = HashMap<PathBuf, Vec<PathBuf>>;

impl Workbench {
    /// Write every unsaved buffer to its recovery draft. Any failure must stop
    /// the switch, because the in-memory text is dropped afterwards.
    pub(super) fn keep_unsaved_editors(&self, cx: &App) -> Result<Vec<PathBuf>, String> {
        let mut files = Vec::new();
        for editor in self.all_editor_owners() {
            files.extend(editor.read(cx).keep_unsaved_for_switch(cx)?);
        }
        Ok(files)
    }

    /// Names of everything unsaved that goes away with `folder`: in open tabs
    /// and in the drafts of a workspace that was left before.
    pub(super) fn unsaved_below(&self, folder: &Path, cx: &App) -> UnsavedBelow {
        let mut found = self.draft_store()
            .map(|store| store.unsaved_below(folder))
            .unwrap_or_default();
        if self.model.root().starts_with(folder) {
            for editor in self.all_editor_owners() {
                found.names.extend(editor.read(cx).unsaved_names(folder));
            }
        }
        found.names.sort();
        found.names.dedup();
        found
    }

    pub(super) fn open_restored_file(
        &mut self,
        root: &Path,
        path: &Path,
        cx: &mut Context<Self>,
    ) -> std::io::Result<()> {
        if let Some(editor) = self.editor.clone() {
            return editor.update(cx, |editor, cx| editor.open_from_folder(root, path, cx)).map(drop);
        }
        let mut tabs = EditorTabs::new(self.draft_store());
        tabs.open_file_at_start(root, path)?;
        self.install_editor(tabs, cx);
        Ok(())
    }

    /// Reopen before the saved layout so unsaved files win the tab limit.
    /// A file that cannot open keeps its draft and is tried again next time.
    pub(super) fn reopen_unsaved_files(&mut self, cx: &mut Context<Self>) -> usize {
        let root = self.model.root().to_path_buf();
        let mut failed = Vec::new();
        for path in self.unsaved_workspace_files.remove(&root).unwrap_or_default() {
            let folder = alera_gpui_desktop::dropped_files::document_root(&root, &path);
            match self.open_restored_file(&folder, &path, cx) {
                Ok(()) => { self.model.release_path(&path); }
                Err(_) => failed.push(path),
            }
        }
        let count = failed.len();
        if count > 0 {
            self.unsaved_workspace_files.insert(root, failed);
        }
        count
    }
}
