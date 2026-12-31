//! Host synchronization for scratch drafts, isolated from local recovery I/O.
use super::*;
use crate::runtime_bridge::HostScratchDocument;
use std::collections::HashMap;

pub struct SharedScratchRestore {
    pub documents: Vec<EditorDocument>,
    pub confirmed_local_writes: HashMap<String, String>,
    pub conflicts: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LocalScratchSyncPlan {
    AlreadyConfirmed,
    UploadLocal,
    AdoptHost,
    PreserveConflict,
}

fn local_scratch_sync_plan(
    local: &EditorDocument,
    remote: &HostScratchDocument,
) -> LocalScratchSyncPlan {
    if local.content == remote.content {
        LocalScratchSyncPlan::AlreadyConfirmed
    } else if local.scratch_revision() == remote.revision {
        LocalScratchSyncPlan::UploadLocal
    } else if remote.revision > local.scratch_revision()
        && local.scratch_revision() > 0
        && local.scratch_synced_content().as_deref() == Some(local.content.as_str())
    {
        LocalScratchSyncPlan::AdoptHost
    } else {
        LocalScratchSyncPlan::PreserveConflict
    }
}

fn should_restore_host_scratch(tab_id: &str, conflicts: &[String]) -> bool {
    !conflicts.iter().any(|conflict| conflict.as_str() == tab_id)
}

impl EditorDraftStore {
    pub fn restore_shared_scratch(&self, root: &Path) -> io::Result<SharedScratchRestore> {
        let root = checked_root(root)?;
        let local = self
            .scratch_entries(&root)?
            .iter()
            .map(|path| self.read_scratch(&root, path))
            .collect::<io::Result<Vec<_>>>()?;
        let (Some(host), Some(workspace_id)) =
            (self.host.as_ref(), self.host_workspace_id.as_deref())
        else {
            return Ok(SharedScratchRestore {
                documents: local,
                confirmed_local_writes: HashMap::new(),
                conflicts: Vec::new(),
            });
        };
        match host.host_supports_shared_scratch() {
            Ok(true) => {}
            Ok(false) => {
                return Ok(SharedScratchRestore {
                    documents: local,
                    confirmed_local_writes: HashMap::new(),
                    conflicts: Vec::new(),
                });
            }
            Err(error) => return Err(error),
        }
        let mut tabs = host.host_scratch_tabs(workspace_id)?;
        let mut confirmed_local_writes = HashMap::new();
        let mut local_recovery = Vec::new();
        let mut conflicts = Vec::new();
        for document in local {
            let id = document
                .scratch_id
                .as_deref()
                .ok_or_else(|| scratch_recovery::invalid("Missing scratch identity"))?
                .to_owned();
            if !tabs.iter().any(|tab| tab.id == id) {
                if document.scratch_revision() > 0 {
                    local_recovery.push(document);
                    continue;
                }
                tabs.push(host.host_scratch_ensure(
                    workspace_id,
                    &id,
                    document.scratch_title.as_deref().unwrap_or("Untitled"),
                )?);
            }
            let remote = host.host_scratch_read(workspace_id, &id)?;
            let plan = local_scratch_sync_plan(&document, &remote);
            let confirmed = match plan {
                LocalScratchSyncPlan::AlreadyConfirmed => remote,
                LocalScratchSyncPlan::UploadLocal => {
                    let saved = match host.host_scratch_compare_and_set(
                        workspace_id,
                        &id,
                        remote.revision,
                        &document.content,
                    ) {
                        Ok(saved) => saved,
                        Err(error)
                            if error
                                .to_string()
                                .contains("workspace_scratch_revision_conflict") =>
                        {
                            let _latest = host.host_scratch_read(workspace_id, &id)?;
                            conflicts.push(id);
                            local_recovery.push(document);
                            continue;
                        }
                        Err(error) => return Err(error),
                    };
                    let readback = host.host_scratch_read(workspace_id, &id)?;
                    if readback.revision < saved.revision
                        || readback.content != document.content
                    {
                        conflicts.push(id);
                        local_recovery.push(document);
                        continue;
                    }
                    readback
                }
                LocalScratchSyncPlan::AdoptHost => remote,
                LocalScratchSyncPlan::PreserveConflict => {
                    conflicts.push(id.clone());
                    local_recovery.push(document);
                    continue;
                }
            };
            if confirmed.content == document.content {
                confirmed_local_writes.insert(id, document.content.clone());
            }
            if confirmed.content == document.content || plan == LocalScratchSyncPlan::AdoptHost {
                self.remove_local_scratch_if_unchanged(&document)?;
            }
        }
        let mut documents = local_recovery;
        for tab in tabs {
            if !should_restore_host_scratch(&tab.id, &conflicts) {
                continue;
            }
            let remote = host.host_scratch_read(workspace_id, &tab.id)?;
            if remote.content.len() > MAX_EDITOR_BYTES || remote.content.contains('\0') {
                return Err(scratch_recovery::invalid(
                    "Host scratch text exceeds the GPUI editor limit",
                ));
            }
            let mut document = EditorDocument::scratch(&root)?;
            document.scratch_id = Some(tab.id);
            document.scratch_title = Some(tab.title);
            document.set_scratch_revision(remote.revision);
            document.content = remote.content;
            document.touched();
            document.set_scratch_synced_content(&document.content);
            let cursor = document.content.len();
            document.selection = cursor..cursor;
            documents.push(document);
        }
        Ok(SharedScratchRestore {
            documents,
            confirmed_local_writes,
            conflicts,
        })
    }

    pub fn shared_scratch_enabled(&self) -> bool {
        self.host
            .as_ref()
            .is_some_and(|host| matches!(host.host_supports_shared_scratch(), Ok(true)))
    }

    pub(super) fn remove_scratch(&self, doc: &EditorDocument) -> io::Result<()> {
        let Some(id) = doc.scratch_id.as_deref() else {
            return Ok(());
        };
        if let (Some(host), Some(workspace_id)) =
            (self.host.as_ref(), self.host_workspace_id.as_deref())
        {
            match host.host_supports_shared_scratch() {
                Ok(true) => {
                    host.host_scratch_remove(workspace_id, id)?;
                    return self.remove_local_scratch(doc);
                }
                Ok(false) => {}
                Err(error) => return Err(error),
            }
        }
        self.remove_local_scratch(doc)
    }

    pub(crate) fn rename_scratch(
        &self,
        doc: &mut EditorDocument,
        title: &str,
    ) -> io::Result<()> {
        let title = title.trim();
        if title.is_empty() || title.len() > 512 || title.chars().any(char::is_control) {
            return Err(scratch_recovery::invalid("Invalid scratch title"));
        }
        let id = doc
            .scratch_id
            .as_deref()
            .ok_or_else(|| scratch_recovery::invalid("Missing scratch identity"))?;
        if let (Some(host), Some(workspace_id)) =
            (self.host.as_ref(), self.host_workspace_id.as_deref())
        {
            match host.host_supports_shared_scratch() {
                Ok(true) => {
                    match host.host_scratch_rename(
                        workspace_id,
                        id,
                        doc.scratch_title.as_deref().unwrap_or("Untitled"),
                        title,
                    ) {
                        Ok(tab) => doc.set_scratch_title(tab.title),
                        Err(error) if error.kind() == io::ErrorKind::Unsupported => {
                            doc.set_scratch_title(title.to_owned());
                            self.persist_local_scratch(doc)?;
                            doc.set_scratch_synced_content(&doc.content);
                        }
                        Err(error) if error.kind() == io::ErrorKind::NotFound => {
                            doc.set_scratch_title(title.to_owned());
                            self.persist_local_scratch(doc)?;
                        }
                        Err(error) => return Err(error),
                    }
                    return Ok(());
                }
                Ok(false) => {}
                Err(error) => return Err(error),
            }
        }
        doc.set_scratch_title(title.to_owned());
        self.persist_local_scratch(doc)?;
        doc.set_scratch_synced_content(&doc.content);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor_tabs::EditorTabs;

    #[test]
    fn one_scratch_conflict_does_not_block_other_documents() {
        let root = tempfile::tempdir().unwrap();
        let mut conflicted = EditorDocument::scratch(root.path()).unwrap();
        conflicted.scratch_id = Some("scratch-conflict".to_owned());
        conflicted.content = "local conflict".to_owned();
        conflicted.set_scratch_revision(1);
        conflicted.set_scratch_synced_content("old baseline");

        let mut independent = EditorDocument::scratch(root.path()).unwrap();
        independent.scratch_id = Some("scratch-independent".to_owned());
        independent.content = "local update".to_owned();
        independent.set_scratch_revision(3);
        independent.set_scratch_synced_content("older text");

        let remote = [
            HostScratchDocument {
                workspace_id: "workspace-1".to_owned(),
                tab_id: "scratch-conflict".to_owned(),
                revision: 2,
                content: "Host conflict".to_owned(),
            },
            HostScratchDocument {
                workspace_id: "workspace-1".to_owned(),
                tab_id: "scratch-independent".to_owned(),
                revision: 3,
                content: "older text".to_owned(),
            },
        ];

        let plans = [&conflicted, &independent]
            .into_iter()
            .zip(remote.iter())
            .map(|(local, remote)| local_scratch_sync_plan(local, remote))
            .collect::<Vec<_>>();

        assert_eq!(plans.len(), 2);
        assert_eq!(plans[0], LocalScratchSyncPlan::PreserveConflict);
        assert_eq!(plans[1], LocalScratchSyncPlan::UploadLocal);
        let conflicts = [&conflicted, &independent]
            .into_iter()
            .zip(remote.iter())
            .filter_map(|(local, remote)| {
                (local_scratch_sync_plan(local, remote)
                    == LocalScratchSyncPlan::PreserveConflict)
                    .then(|| local.scratch_id().unwrap().to_owned())
            })
            .collect::<Vec<_>>();
        assert_eq!(conflicts, vec!["scratch-conflict".to_owned()]);
        assert!(!should_restore_host_scratch("scratch-conflict", &conflicts));
        assert!(should_restore_host_scratch("scratch-independent", &conflicts));
    }

    #[test]
    fn conflicted_scratch_keeps_local_text_and_draft_across_sync_and_tab_switch() {
        let root = tempfile::tempdir().unwrap();
        let state = tempfile::tempdir().unwrap();
        let store = EditorDraftStore::new(state.path());
        let scratch_id = "550e8400-e29b-41d4-a716-446655440000";
        let host = HostScratchDocument {
            workspace_id: "workspace-1".to_owned(),
            tab_id: scratch_id.to_owned(),
            revision: 2,
            content: "Host text".to_owned(),
        };

        let mut local = EditorDocument::scratch(root.path()).unwrap();
        local.scratch_id = Some(scratch_id.to_owned());
        local.set_scratch_revision(1);
        local.set_scratch_synced_content("previous Host text");
        local.content = "local conflict text".to_owned();
        store.persist_local_scratch(&local).unwrap();
        assert_eq!(
            local_scratch_sync_plan(&local, &host),
            LocalScratchSyncPlan::PreserveConflict
        );

        let conflicts = vec![scratch_id.to_owned()];
        let mut tabs = EditorTabs::new(Some(store.clone()));
        assert_eq!(tabs.restore_scratch_drafts(root.path()).unwrap(), 1);
        tabs.open_scratch(root.path()).unwrap();
        assert!(tabs.activate(0));

        let first_snapshot = store
            .restore_scratch(root.path())
            .unwrap()
            .into_iter()
            .find(|document| document.scratch_id() == Some(scratch_id))
            .unwrap();
        tabs.reconcile_shared_scratch_documents(
            root.path(),
            vec![first_snapshot],
            &HashMap::new(),
            &conflicts,
        )
        .unwrap();
        assert_eq!(tabs.document().unwrap().content(), "local conflict text");
        assert_eq!(
            tabs.document().unwrap().scratch_synced_content().as_deref(),
            Some("previous Host text")
        );

        let local_text_len = tabs.document().unwrap().content().len();
        tabs.document_mut()
            .unwrap()
            .set_selection(0..local_text_len)
            .unwrap();
        tabs.document_mut()
            .unwrap()
            .replace(None, "local text after conflict")
            .unwrap();
        tabs.persist_draft().unwrap();

        let next_snapshot = store
            .restore_scratch(root.path())
            .unwrap()
            .into_iter()
            .find(|document| document.scratch_id() == Some(scratch_id))
            .unwrap();
        assert_eq!(
            local_scratch_sync_plan(&next_snapshot, &host),
            LocalScratchSyncPlan::PreserveConflict
        );
        tabs.reconcile_shared_scratch_documents(
            root.path(),
            vec![next_snapshot],
            &HashMap::new(),
            &conflicts,
        )
        .unwrap();
        tabs.open_scratch(root.path()).unwrap();
        assert!(tabs.activate(0));
        assert!(tabs.activate(1));
        assert!(tabs.activate(0));
        assert_eq!(
            tabs.document().unwrap().content(),
            "local text after conflict"
        );

        let returned_snapshot = store
            .restore_scratch(root.path())
            .unwrap()
            .into_iter()
            .find(|document| document.scratch_id() == Some(scratch_id))
            .unwrap();
        assert_eq!(returned_snapshot.content(), "local text after conflict");
        assert_eq!(
            returned_snapshot.scratch_synced_content().as_deref(),
            Some("previous Host text")
        );
        assert_eq!(
            local_scratch_sync_plan(&returned_snapshot, &host),
            LocalScratchSyncPlan::PreserveConflict
        );
    }
}
