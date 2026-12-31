//! Creating, sleeping and removing managed workspaces and their worktrees.
use super::*;

impl RuntimeCliBridge {
    /// Use Classic's Host-managed create flow for registered projects.
    /// The Host owns Git, workspace registration and setup; GPUI never falls
    /// back to an unregistered Git checkout after a Host error.
    pub fn create_managed_workspace(
        &self,
        project_id: &str,
        project_root: &Path,
        branch: &str,
        reuse_existing_branch: bool,
        source_branch: Option<&str>,
    ) -> io::Result<PathBuf> {
        if project_id.is_empty()
            || project_id.starts_with('-')
            || project_id.len() > 128
            || !project_id.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
            })
        {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "Invalid project ID",
            ));
        }
        crate::worktree_manager::validate_branch(branch)?;

        let mut command = windowless_command(&self.executable);
        command
            .arg("workspace")
            .arg("--json")
            .arg("--runtime-dir")
            .arg(&self.runtime_dir)
            .args(workspace_add_arguments(
                project_id,
                branch,
                reuse_existing_branch,
                source_branch,
            ));
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn()?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("Managed workspace create output unavailable"))?;
        const LIMIT: u64 = 512 * 1024;
        let reader = thread::spawn(move || -> io::Result<Vec<u8>> {
            let mut bytes = Vec::new();
            stdout.take(LIMIT + 1).read_to_end(&mut bytes)?;
            Ok(bytes)
        });
        // Drained while waiting, so a long report cannot block the CLI.
        let stderr = child.stderr.take();
        let reasons = thread::spawn(move || -> Vec<u8> {
            let mut bytes = Vec::new();
            if let Some(mut stderr) = stderr {
                let _ = stderr.by_ref().take(16 * 1024).read_to_end(&mut bytes);
                let _ = io::copy(&mut stderr, &mut io::sink());
            }
            bytes
        });
        let status = match wait_with_timeout(&mut child, Duration::from_secs(180)) {
            Ok(status) => status,
            Err(error) => {
                let _ = reader.join();
                let _ = reasons.join();
                return Err(error);
            }
        };
        let bytes = reader
            .join()
            .map_err(|_| io::Error::other("Managed workspace output reader panicked"))??;
        let reason = reasons.join().unwrap_or_default();
        if !status.success() {
            return Err(io::Error::other(creation_refusal(&reason)));
        }
        if bytes.len() as u64 > LIMIT {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Managed workspace response too large",
            ));
        }
        let result: Value = serde_json::from_slice(&bytes)
            .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))?;
        let path = result
            .pointer("/workspace/path")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                io::Error::new(ErrorKind::InvalidData, "Host omitted new workspace path")
            })?;
        let path = dunce::canonicalize(path)?;
        let manager = crate::worktree_manager::WorktreeManager::discover(project_root)?;
        if !manager
            .list()?
            .iter()
            .any(|entry| entry.path == path && !entry.is_primary)
        {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Host response is not a registered linked Git worktree",
            ));
        }
        Ok(path)
    }

    /// Sleep a Classic workspace, closing Host-managed tabs/sessions without
    /// deleting its branch, worktree or files. UI must confirm first.
    pub fn sleep_registered_workspace(&self, workspace_id: &str) -> io::Result<()> {
        validate_catalog_identifier(workspace_id)?;
        let mut command = windowless_command(&self.executable);
        command
            .arg("workspace")
            .arg("--json")
            .arg("--runtime-dir")
            .arg(&self.runtime_dir)
            .arg("sleep")
            .arg("--id")
            .arg(workspace_id)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let mut child = command.spawn()?;
        if !wait_with_timeout(&mut child, Duration::from_secs(60))?.success() {
            let mut reason = Vec::new();
            if let Some(stderr) = child.stderr.take() {
                stderr.take(4096).read_to_end(&mut reason)?;
            }
            let reason = String::from_utf8_lossy(&reason);
            return Err(io::Error::other(match reason.trim() {
                "" => "Classic Host workspace sleep refused".to_owned(),
                reason => reason.chars().take(1024).collect(),
            }));
        }
        Ok(())
    }

    /// False as well while the Host cannot answer.
    pub fn host_can_delete_branches(&self) -> bool {
        self.runtime_status_bytes()
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .is_some_and(|status| {
                status["host"]["runtimeCapabilities"]
                    .as_array()
                    .is_some_and(|known| {
                        known
                            .iter()
                            .any(|name| name == "workspaceRemovalBranchChoiceV1")
                    })
            })
    }

    /// Host-managed cleanup of a *registered* worktree, never a direct Git
    /// prune. The Host revalidates the exact checkout and removes it without
    /// force. The local branch is kept unless `branch` is given.
    pub fn remove_registered_worktree(
        &self,
        workspace_id: &str,
        project_root: &Path,
        target: &Path,
        continued: bool,
        branch: Option<&BranchRemoval>,
        mut on_step: impl FnMut(WorktreeStep),
    ) -> io::Result<RemovalOutcome> {
        validate_catalog_identifier(workspace_id)?;
        let manager = crate::worktree_manager::WorktreeManager::discover(project_root)?;
        // Require a clean, linked, unlocked checkout without deleting anything
        // yet. The Host alone judges whether it lies in storage Alera manages.
        let target = if continued && !manager.list()?.iter().any(|entry| entry.path == target) {
            // Git gave this folder up in an earlier attempt. Only the Host
            // knows whether it may finish the rest.
            target.to_path_buf()
        } else {
            manager.preflight_checkout(target)?
        };
        // Never remove the checkout that hosts this UI or its CLI binary.
        for location in [
            std::env::current_exe(),
            dunce::canonicalize(&self.executable),
        ] {
            if let Ok(path) = location.and_then(|path| dunce::canonicalize(path)) {
                if path.starts_with(&target) {
                    return Err(io::Error::other(
                        "Worktree contains the running Alera executable",
                    ));
                }
            }
        }
        let catalog = crate::runtime_catalog::parse_runtime_catalog(
            &self.catalog_list_json("project")?,
            &self.catalog_list_json("workspace")?,
        )?;
        let mut matches = catalog
            .workspaces
            .iter()
            .chain(catalog.unlisted.iter().filter(|_| continued))
            .filter(|entry| entry.path == target);
        let workspace = matches
            .next()
            .ok_or_else(|| io::Error::other("Worktree registration changed"))?;
        if workspace.id != workspace_id || matches.next().is_some() {
            return Err(io::Error::other(
                "Worktree registration is ambiguous or changed",
            ));
        }
        let root = dunce::canonicalize(project_root)?;
        if !catalog
            .projects
            .iter()
            .any(|project| project.id == workspace.project_id && project.root == root)
        {
            return Err(io::Error::other("Worktree project changed"));
        }
        let mut command = windowless_command(&self.executable);
        command
            .arg("workspace")
            .arg("--json")
            .arg("--runtime-dir")
            .arg(&self.runtime_dir)
            .arg("remove")
            .arg("--id")
            .arg(workspace_id)
            .arg(if branch.is_some() {
                "--delete-merged-branch"
            } else {
                "--keep-branch"
            })
            .arg("--expected-clean-path")
            .arg(&target)
            .arg("--close-sessions")
            .args(
                branch
                    .and_then(|branch| branch.confirmed_tip.as_ref())
                    .into_iter()
                    .flat_map(|tip| ["--confirm-unmerged", tip.as_str()]),
            )
            .env("ALERA_WORKSPACE_PROGRESS", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        on_step(WorktreeStep::Asked);
        // A dedicated deletion worker owns this wait. Do not kill the CLI
        // and release the local target fence while the Host still removes files.
        // The CLI writes only one short reason to stderr, so it cannot fill up.
        let mut child = command.spawn()?;
        let mut unmerged = None;
        if let Some(stdout) = child.stdout.take() {
            for line in io::BufRead::lines(io::BufReader::new(stdout)) {
                let Ok(line) = serde_json::from_str::<Value>(&line?) else {
                    continue;
                };
                if let Some(step) = line["progress"].as_str().and_then(WorktreeStep::from_host) {
                    on_step(step);
                }
                unmerged = unmerged.or_else(|| UnmergedBranch::from_refusal(&line));
            }
        }
        let output = child.wait_with_output()?;
        if !output.status.success() {
            if let Some(unmerged) = unmerged {
                return Ok(RemovalOutcome::BranchNotMerged(unmerged));
            }
            let reason = String::from_utf8_lossy(&output.stderr);
            let reason: String = reason.trim().chars().take(1024).collect();
            return Err(io::Error::other(format!(
                "Classic Host refused clean Worktree removal: {reason}"
            )));
        }
        Ok(RemovalOutcome::Removed)
    }
}

fn workspace_add_arguments(
    project_id: &str,
    branch: &str,
    reuse_existing_branch: bool,
    source_branch: Option<&str>,
) -> Vec<String> {
    let mut arguments: Vec<String> = ["add", "--project-id", project_id, "--branch", branch]
        .map(str::to_owned)
        .to_vec();
    if reuse_existing_branch {
        arguments.push("--reuse-existing-branch".to_owned());
    } else if let Some(source) = source_branch {
        // One token, so a source can never be read as another option.
        arguments.push(format!("--source-branch={source}"));
    }
    arguments
}

/// The Host's own reason, which the window translates.
fn creation_refusal(stderr: &[u8]) -> String {
    match String::from_utf8_lossy(stderr).trim() {
        "" => "Classic Host rejected managed workspace creation".to_owned(),
        reason => reason.chars().take(1024).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_branch_names_its_source_and_an_existing_one_does_not() {
        assert_eq!(
            workspace_add_arguments("p", "topic", false, Some("origin/main")),
            [
                "add",
                "--project-id",
                "p",
                "--branch",
                "topic",
                "--source-branch=origin/main"
            ],
        );
        assert_eq!(
            workspace_add_arguments("p", "topic", true, Some("main")),
            [
                "add",
                "--project-id",
                "p",
                "--branch",
                "topic",
                "--reuse-existing-branch"
            ],
        );
    }

    #[test]
    fn a_refusal_keeps_the_reason_of_the_host() {
        assert_eq!(
            creation_refusal(b"Source Branch Is Required\n"),
            "Source Branch Is Required"
        );
        assert_eq!(
            creation_refusal(b" "),
            "Classic Host rejected managed workspace creation"
        );
    }
}
