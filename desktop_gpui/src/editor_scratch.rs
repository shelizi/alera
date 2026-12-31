//! Local, bounded scratch recovery. No workspace file is created here.
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

const MAX_SCRATCH_DRAFTS: usize = 24;
static NEXT_ID: AtomicU64 = AtomicU64::new(0);

pub(super) fn new_identity() -> String {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!(
        "{timestamp:032x}{:08x}{:016x}",
        std::process::id(),
        NEXT_ID.fetch_add(1, Ordering::Relaxed)
    )
}

/// Below the folder without it, elsewhere the whole path.
pub(crate) fn shown_file_name(folder: &Path, file: &Path) -> String {
    file.strip_prefix(folder)
        .unwrap_or(file)
        .to_string_lossy()
        .replace('\\', "/")
}

fn valid_identity(id: &str) -> bool {
    crate::editor::valid_scratch_identity(id)
}

pub(super) fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[derive(Serialize, Deserialize)]
struct SavedScratch {
    version: u32,
    root: PathBuf,
    id: String,
    unsaved: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    revision: u64,
    #[serde(default)]
    synced_content: Option<String>,
}

/// What may be lost with a folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UnsavedBelow {
    /// Files below the folder and titles of notes.
    pub names: Vec<String>,
    /// A record could not be read, so there may be more than the names.
    pub unreadable: bool,
}

impl UnsavedBelow {
    pub fn is_empty(&self) -> bool {
        self.names.is_empty() && !self.unreadable
    }
}

fn read_draft_bytes(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?.take(MAX_DRAFT_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_DRAFT_BYTES {
        return Err(invalid("Draft too large"));
    }
    Ok(bytes)
}

impl EditorDraftStore {
    fn scratch_directory(&self, root: &Path) -> PathBuf {
        self.identity_path(root, Path::new("scratch"))
            .with_extension("scratch")
    }

    // Refuse redirected recovery directories rather than writing through them.
    fn check_scratch_directory(&self, root: &Path) -> io::Result<PathBuf> {
        let directory = self.scratch_directory(root);
        for path in [&self.directory, &directory] {
            match fs::symlink_metadata(path) {
                Ok(metadata) if !metadata.is_dir() || metadata.file_type().is_symlink() => {
                    return Err(invalid("Invalid scratch recovery directory"));
                }
                Ok(_) => (),
                Err(error) if error.kind() == io::ErrorKind::NotFound => (),
                Err(error) => return Err(error),
            }
        }
        Ok(directory)
    }

    pub(super) fn scratch_path(&self, doc: &EditorDocument) -> io::Result<PathBuf> {
        let id = doc
            .scratch_id
            .as_deref()
            .filter(|id| valid_identity(id))
            .ok_or_else(|| invalid("Invalid scratch identity"))?;
        Ok(self
            .check_scratch_directory(&doc.root)?
            .join(format!("{id}.json")))
    }

    pub(super) fn scratch_entries(&self, root: &Path) -> io::Result<Vec<PathBuf>> {
        let directory = self.check_scratch_directory(root)?;
        let entries = match fs::read_dir(directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let mut paths = Vec::new();
        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            if path
                .extension()
                .is_some_and(|extension| extension == "json")
            {
                if !entry.file_type()?.is_file() {
                    return Err(invalid("Invalid scratch draft file"));
                }
                paths.push(path);
                if paths.len() > MAX_SCRATCH_DRAFTS {
                    return Err(invalid("Scratch recovery limit reached"));
                }
            }
        }
        paths.sort();
        Ok(paths)
    }

    pub(super) fn persist_scratch(&self, doc: &EditorDocument) -> io::Result<()> {
        self.persist_local_scratch(doc)
    }

    pub(crate) fn persist_local_scratch(&self, doc: &EditorDocument) -> io::Result<()> {
        let destination = self.scratch_path(doc)?;
        let entries = self.scratch_entries(&doc.root)?;
        if !entries.contains(&destination) && entries.len() >= MAX_SCRATCH_DRAFTS {
            return Err(invalid("Scratch recovery limit reached"));
        }
        let draft = SavedScratch {
            version: DRAFT_VERSION,
            root: doc.root.clone(),
            id: doc
                .scratch_id
                .clone()
                .ok_or_else(|| invalid("Missing scratch identity"))?,
            unsaved: doc.content.clone(),
            title: doc.scratch_title.clone(),
            revision: doc.scratch_revision(),
            synced_content: doc.scratch_synced_content(),
        };
        let bytes = serde_json::to_vec(&draft).map_err(|error| invalid(&error.to_string()))?;
        if bytes.len() as u64 > MAX_DRAFT_BYTES {
            return Err(invalid("Draft too large"));
        }
        self.write_draft_bytes(&destination, &bytes)
    }

    pub(super) fn read_scratch(&self, root: &Path, path: &Path) -> io::Result<EditorDocument> {
        if !fs::symlink_metadata(path)?.file_type().is_file() {
            return Err(invalid("Invalid scratch draft file"));
        }
        let file = fs::File::open(path)?;
        if file.metadata()?.len() > MAX_DRAFT_BYTES {
            return Err(invalid("Draft too large"));
        }
        let mut bytes = Vec::new();
        file.take(MAX_DRAFT_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_DRAFT_BYTES {
            return Err(invalid("Draft too large"));
        }
        let saved: SavedScratch =
            serde_json::from_slice(&bytes).map_err(|error| invalid(&error.to_string()))?;
        if saved.version != DRAFT_VERSION
            || saved.root != root
            || !valid_identity(&saved.id)
            || path.file_name() != Some(std::ffi::OsStr::new(&format!("{}.json", saved.id)))
            || saved.unsaved.len() > MAX_EDITOR_BYTES
            || saved.unsaved.contains('\0')
            || saved.synced_content.as_ref().is_some_and(|content| {
                content.len() > MAX_EDITOR_BYTES || content.contains('\0')
            })
        {
            return Err(invalid("Invalid scratch draft identity/text"));
        }
        let mut document = EditorDocument::scratch(root)?;
        document.scratch_id = Some(saved.id);
        document.scratch_title = saved.title;
        document.set_scratch_revision(saved.revision);
        document.set_scratch_synced_content(saved.synced_content.as_deref().unwrap_or(""));
        document.content = saved.unsaved;
        document.touched();
        let cursor = document.content.len();
        document.selection = cursor..cursor;
        Ok(document)
    }

    /// Everything unsaved that is kept for files and notes below `folder`, also
    /// from an earlier run. Each record is read by itself, so one that is
    /// damaged hides neither the others nor that something may be lost.
    pub fn unsaved_below(&self, folder: &Path) -> UnsavedBelow {
        let mut found = UnsavedBelow::default();
        match fs::read_dir(&self.directory) {
            Ok(entries) => {
                for entry in entries {
                    match entry {
                        Ok(entry) => self.add_unsaved_file(folder, &entry.path(), &mut found),
                        Err(_) => found.unreadable = true,
                    }
                }
            }
            Err(error) => found.unreadable |= error.kind() != io::ErrorKind::NotFound,
        }
        match self.scratch_entries(folder) {
            Ok(notes) => {
                for path in notes {
                    match self.read_scratch(folder, &path) {
                        Ok(note) if note.is_dirty() => found
                            .names
                            .push(note.scratch_title().unwrap_or("Untitled").to_owned()),
                        Ok(_) => (),
                        Err(error) => found.unreadable |= error.kind() != io::ErrorKind::NotFound,
                    }
                }
            }
            Err(_) => found.unreadable = true,
        }
        found.names.sort();
        found.names.dedup();
        found
    }

    fn add_unsaved_file(&self, folder: &Path, record: &Path, found: &mut UnsavedBelow) {
        if record.extension().is_none_or(|extension| extension != "json") {
            return;
        }
        let bytes = match read_draft_bytes(record) {
            Ok(bytes) => bytes,
            Err(error) => {
                found.unreadable |= error.kind() != io::ErrorKind::NotFound;
                return;
            }
        };
        match serde_json::from_slice::<SavedDraft>(&bytes) {
            Ok(saved) => {
                if saved.path.starts_with(folder) && saved.unsaved != saved.disk_original {
                    found.names.push(shown_file_name(folder, &saved.path));
                }
            }
            // The name of a record tells nothing. One that still names a file
            // elsewhere is of no concern here.
            Err(_) => {
                let elsewhere = serde_json::from_slice::<serde_json::Value>(&bytes)
                    .ok()
                    .and_then(|value| value.get("path")?.as_str().map(PathBuf::from))
                    .is_some_and(|path| path.is_absolute() && !path.starts_with(folder));
                found.unreadable |= !elsewhere;
            }
        }
    }

    /// Discover unsaved scratch buffers for exactly this canonical workspace.
    /// All records are validated before returning; failures leave disk untouched.
    /// Text is local plaintext, subject to the editor byte and 24 draft limits.
    pub fn restore_scratch(&self, root: &Path) -> io::Result<Vec<EditorDocument>> {
        Ok(self.restore_shared_scratch(root)?.documents)
    }

    pub(super) fn restore_scratch_document(&self, doc: &mut EditorDocument) -> io::Result<bool> {
        let path = self.scratch_path(doc)?;
        match self.read_scratch(&doc.root, &path) {
            Ok(restored) => {
                *doc = restored;
                Ok(true)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn remove_local_scratch(&self, doc: &EditorDocument) -> io::Result<()> {
        match fs::remove_file(self.scratch_path(doc)?) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn remove_local_scratch_if_unchanged(
        &self,
        expected: &EditorDocument,
    ) -> io::Result<()> {
        let path = self.scratch_path(expected)?;
        let current = match self.read_scratch(&expected.root, &path) {
            Ok(current) => current,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        if current.scratch_id != expected.scratch_id
            || current.scratch_revision() != expected.scratch_revision()
            || current.content != expected.content
            || current.scratch_title != expected.scratch_title
            || current.scratch_synced_content() != expected.scratch_synced_content()
        {
            return Ok(());
        }
        self.remove_local_scratch(expected)
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor_session::{CloseEffect, EditorSession};

    #[test]
    fn everything_unsaved_below_a_folder_is_named_also_after_a_restart() {
        let project = tempfile::tempdir().unwrap();
        let state = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(project.path()).unwrap();
        let worktree = root.join("feature");
        fs::create_dir_all(worktree.join("src")).unwrap();
        for (folder, name) in [(&worktree, "src/main.rs"), (&worktree, "clean.txt"), (&root, "other.txt")] {
            fs::write(folder.join(name), "disk").unwrap();
        }
        let store = EditorDraftStore::new(state.path());
        for (folder, name) in [(&worktree, "src/main.rs"), (&root, "other.txt")] {
            let mut doc = EditorDocument::open(folder, folder.join(name)).unwrap();
            doc.replace(None, " more").unwrap();
            store.persist(&doc).unwrap();
        }
        let mut note = EditorDocument::scratch(&worktree).unwrap();
        note.replace(None, "remember").unwrap();
        note.scratch_title = Some("Ideas".into());
        store.persist(&note).unwrap();

        let restarted = EditorDraftStore::new(state.path());
        let found = restarted.unsaved_below(&worktree);
        assert_eq!(found.names, ["Ideas", "src/main.rs"]);
        assert!(!found.unreadable);
        assert!(restarted.unsaved_below(&root.join("elsewhere")).is_empty());
        let unused = EditorDraftStore::new(state.path().join("unused"));
        assert!(unused.unsaved_below(&worktree).is_empty());
    }

    #[test]
    fn a_record_that_cannot_be_read_may_be_unsaved_and_hides_no_other() {
        let project = tempfile::tempdir().unwrap();
        let state = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(project.path()).unwrap();
        let store = EditorDraftStore::new(state.path());
        let mut note = EditorDocument::scratch(&root).unwrap();
        note.replace(None, "remember").unwrap();
        note.scratch_title = Some("Ideas".into());
        store.persist(&note).unwrap();
        let too_large = " ".repeat(MAX_DRAFT_BYTES as usize + 1);

        let damaged_note = store.scratch_path(&note).unwrap()
            .with_file_name("36e5ae42-15da-4ba7-8f8b-2ae019b49f1a.json");
        let damaged_file = state.path().join("editor-drafts").join("draft-broken.json");
        for damaged in [&damaged_note, &damaged_file] {
            for content in ["{", too_large.as_str()] {
                fs::write(damaged, content).unwrap();
                let found = store.unsaved_below(&root);
                assert_eq!(found.names, ["Ideas"]);
                assert!(found.unreadable);
            }
            fs::remove_file(damaged).unwrap();
        }

        // It is damaged, but still tells that it belongs to another folder.
        let elsewhere = serde_json::json!({"path": root.with_file_name("elsewhere").join("a.txt")});
        fs::write(&damaged_file, elsewhere.to_string()).unwrap();
        assert!(!store.unsaved_below(&root).unreadable);
        let here = serde_json::json!({"path": root.join("a.txt")});
        fs::write(&damaged_file, here.to_string()).unwrap();
        assert!(store.unsaved_below(&root).unreadable);
        fs::remove_file(&damaged_file).unwrap();

        // The list of notes itself cannot be read.
        let notes = damaged_note.parent().unwrap();
        fs::remove_dir_all(notes).unwrap();
        fs::write(notes, "not a folder").unwrap();
        let found = store.unsaved_below(&root);
        assert!(found.names.is_empty() && found.unreadable && !found.is_empty());
    }

    #[test]
    fn classic_tab_identity_and_title_survive_local_scratch_recovery() {
        let workspace = tempfile::tempdir().unwrap();
        let state = tempfile::tempdir().unwrap();
        let store = EditorDraftStore::new(state.path());
        let mut doc = EditorDocument::scratch(workspace.path()).unwrap();
        doc.scratch_id = Some("36e5ae42-15da-4ba7-8f8b-2ae019b49f1a".to_owned());
        doc.scratch_title = Some("Shared title".to_owned());
        doc.set_scratch_revision(3);
        doc.set_scratch_synced_content("Previous Host text");
        doc.replace(None, "Classic text").unwrap();
        store.persist(&doc).unwrap();

        let restored = store.restore_scratch(workspace.path()).unwrap();
        assert_eq!(restored.len(), 1);
        assert_eq!(restored[0].scratch_id(), doc.scratch_id());
        assert_eq!(restored[0].scratch_title(), Some("Shared title"));
        assert_eq!(restored[0].scratch_revision(), 3);
        assert_eq!(
            restored[0].scratch_synced_content().as_deref(),
            Some("Previous Host text")
        );
        assert_eq!(restored[0].content(), "Classic text");
    }

    #[test]
    fn invalid_scratch_records_never_change_workspace_or_existing_tabs() {
        let workspace = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let state = tempfile::tempdir().unwrap();
        let store = EditorDraftStore::new(state.path());
        let mut doc = EditorDocument::scratch(workspace.path()).unwrap();
        doc.replace(None, "safe").unwrap();
        store.persist(&doc).unwrap();
        let path = store.scratch_path(&doc).unwrap();
        let original = fs::read(&path).unwrap();
        let mut tabs = crate::editor_tabs::EditorTabs::new(Some(store.clone()));
        tabs.open_scratch(workspace.path()).unwrap();
        tabs.document_mut().unwrap().replace(None, "live").unwrap();
        for corruption in [
            "not-json".to_string(),
            " ".repeat(MAX_DRAFT_BYTES as usize + 1),
        ] {
            fs::write(&path, corruption).unwrap();
            assert!(tabs.restore_scratch_drafts(workspace.path()).is_err());
            assert_eq!(tabs.tab_labels().len(), 1);
            assert_eq!(tabs.document().unwrap().content(), "live");
        }
        for (key, value) in [
            (
                "root",
                serde_json::to_value(checked_root(other.path()).unwrap()).unwrap(),
            ),
            ("id", serde_json::json!("../../escaped")),
            ("unsaved", serde_json::json!("bad\0text")),
        ] {
            let mut record: serde_json::Value = serde_json::from_slice(&original).unwrap();
            record[key] = value;
            fs::write(&path, serde_json::to_vec(&record).unwrap()).unwrap();
            assert!(store.restore_scratch(workspace.path()).is_err());
        }
        fs::write(&path, &original).unwrap();
        assert_eq!(
            store.restore_scratch(workspace.path()).unwrap()[0].content(),
            "safe"
        );
        assert_eq!(fs::read_dir(workspace.path()).unwrap().count(), 0);
        assert_eq!(fs::read_dir(other.path()).unwrap().count(), 0);
    }

    #[test]
    fn failed_persist_preserves_previous_draft_and_ime_is_never_persisted() {
        let workspace = tempfile::tempdir().unwrap();
        let state = tempfile::tempdir().unwrap();
        let store = EditorDraftStore::new(state.path());
        let mut doc = EditorDocument::scratch(workspace.path()).unwrap();
        doc.replace(None, "committed").unwrap();
        store.persist(&doc).unwrap();
        doc.replace_and_mark(None, "ㄅ", Some(1..1)).unwrap();
        store.persist(&doc).unwrap();
        assert_eq!(
            store.restore_scratch(workspace.path()).unwrap()[0].content(),
            "committed"
        );
        doc.unmark();
        let end = doc.content().len();
        doc.replace(Some(0..end), &"\u{1}".repeat(MAX_EDITOR_BYTES))
            .unwrap();
        assert!(store.persist(&doc).is_err());
        assert_eq!(
            store.restore_scratch(workspace.path()).unwrap()[0].content(),
            "committed"
        );
        assert_eq!(doc.content().len(), MAX_EDITOR_BYTES);
    }

    #[test]
    fn cleanup_failure_keeps_tab_open_and_save_as_reports_written_file() {
        let workspace = tempfile::tempdir().unwrap();
        let state = tempfile::tempdir().unwrap();
        let store = EditorDraftStore::new(state.path());
        let mut session = EditorSession::new(Some(store.clone()));
        session.open_scratch(workspace.path()).unwrap();
        session
            .document_mut()
            .unwrap()
            .replace(None, "recover")
            .unwrap();
        session.persist_draft().unwrap();
        let path = store.scratch_path(session.document().unwrap()).unwrap();
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(matches!(session.close(true), CloseEffect::Armed));
        assert!(matches!(
            session.close(true),
            CloseEffect::DraftClearFailed(_)
        ));
        assert_eq!(session.document().unwrap().content(), "recover");
        let saved = workspace.path().join("saved.txt");
        let outcome = session.save_as(&saved, false);
        assert!(outcome.wrote_file() && outcome.status().contains("cleanup failed"));
        assert_eq!(fs::read_to_string(saved).unwrap(), "recover");
        assert!(matches!(
            session.close(false),
            CloseEffect::DraftClearFailed(_)
        ));
        fs::remove_dir(path).unwrap();
        assert!(session.close(false).closed());
    }

    #[test]
    fn scratch_count_is_bounded_and_existing_drafts_remain_updatable() {
        let workspace = tempfile::tempdir().unwrap();
        let state = tempfile::tempdir().unwrap();
        let store = EditorDraftStore::new(state.path());
        let mut tabs = crate::editor_tabs::EditorTabs::new(Some(store.clone()));
        tabs.open_scratch(workspace.path()).unwrap();
        tabs.document_mut().unwrap().replace(None, "keep in memory").unwrap();
        let mut documents = Vec::new();
        for _ in 1..MAX_SCRATCH_DRAFTS {
            let doc = EditorDocument::scratch(workspace.path()).unwrap();
            store.persist(&doc).unwrap();
            documents.push(doc);
        }
        let extra = EditorDocument::scratch(workspace.path()).unwrap();
        assert!(store.persist(&extra).is_err());
        documents[0].replace(None, "updated").unwrap();
        store.persist(&documents[0]).unwrap();
        assert_eq!(
            store.restore_scratch(workspace.path()).unwrap().len(),
            MAX_SCRATCH_DRAFTS
        );
        store.remove(&documents[0]).unwrap();
        store.persist(&extra).unwrap();
        let overflow = store
            .scratch_path(&extra)
            .unwrap()
            .with_file_name("overflow.json");
        fs::write(overflow, b"{}").unwrap();
        assert!(tabs.restore_scratch_drafts(workspace.path()).is_err());
        assert_eq!(tabs.tab_labels().len(), 1);
        assert_eq!(tabs.document().unwrap().content(), "keep in memory");
    }

    #[test]
    fn workspace_switch_refuses_when_scratch_draft_cannot_be_persisted() {
        let workspace = tempfile::tempdir().unwrap();
        let state = tempfile::tempdir().unwrap();
        let store = EditorDraftStore::new(state.path());
        let mut tabs = crate::editor_tabs::EditorTabs::new(Some(store.clone()));
        tabs.open_scratch(workspace.path()).unwrap();
        tabs.document_mut()
            .unwrap()
            .replace(None, "still in memory")
            .unwrap();
        let blocked = store.scratch_path(tabs.document().unwrap()).unwrap();
        fs::remove_file(&blocked).unwrap();
        fs::create_dir(&blocked).unwrap();
        assert!(tabs.keep_unsaved_for_switch().is_err());
        assert_eq!(tabs.document().unwrap().content(), "still in memory");
    }
}
