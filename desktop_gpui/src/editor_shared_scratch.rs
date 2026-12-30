//! Host synchronization for scratch drafts, isolated from local recovery I/O.
use super::*;
use std::collections::HashMap;

pub struct SharedScratchRestore {
    pub documents: Vec<EditorDocument>,
    pub confirmed_local_writes: HashMap<String, String>,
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
            });
        };
        match host.host_supports_shared_scratch() {
            Ok(true) => {}
            Ok(false) => {
                return Ok(SharedScratchRestore {
                    documents: local,
                    confirmed_local_writes: HashMap::new(),
                });
            }
            Err(error) => return Err(error),
        }
        let mut tabs = host.host_scratch_tabs(workspace_id)?;
        let mut confirmed_local_writes = HashMap::new();
        let mut local_recovery = Vec::new();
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
            let was_clean_at_known_revision = document.scratch_revision() > 0
                && document.scratch_synced_content().as_deref() == Some(document.content.as_str());
            let confirmed = if remote.content == document.content {
                remote
            } else if remote.revision == document.scratch_revision() {
                let saved = host.host_scratch_compare_and_set(
                    workspace_id,
                    &id,
                    remote.revision,
                    &document.content,
                )?;
                let readback = host.host_scratch_read(workspace_id, &id)?;
                if readback.revision != saved.revision || readback.content != document.content {
                    return Err(scratch_recovery::invalid(
                        "Host did not confirm the migrated scratch draft",
                    ));
                }
                readback
            } else if was_clean_at_known_revision {
                remote
            } else {
                return Err(scratch_recovery::invalid(
                    "Local and Host scratch copies differ; both were preserved",
                ));
            };
            if confirmed.content == document.content {
                confirmed_local_writes.insert(id, document.content.clone());
            }
            if confirmed.content == document.content || was_clean_at_known_revision {
                self.remove_local_scratch_if_unchanged(&document)?;
            }
        }
        let mut documents = local_recovery;
        for tab in tabs {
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
            document.set_scratch_synced_content(&document.content);
            let cursor = document.content.len();
            document.selection = cursor..cursor;
            documents.push(document);
        }
        Ok(SharedScratchRestore {
            documents,
            confirmed_local_writes,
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
