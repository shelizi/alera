//! How far the removal or sleep of a Worktree has come. No GPUI types here.
//! Only steps that really began are shown, so an older Host that reports none
//! leaves the row at "Removing" without a step.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorktreeOperation {
    Remove,
    Sleep,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorktreeStep {
    /// Behind other Worktrees of the same request.
    Waiting,
    Checking,
    /// Handed to the Host, which has not reported a step.
    Asked,
    ClosingSessions,
    RemovingFolder,
    UpdatingList,
}

impl WorktreeStep {
    /// The name the Host uses in `workspaceRemovalProgress`.
    pub fn from_host(name: &str) -> Option<Self> {
        match name {
            "checking" => Some(Self::Checking),
            "closingSessions" => Some(Self::ClosingSessions),
            "removingFolder" => Some(Self::RemovingFolder),
            "updatingList" => Some(Self::UpdatingList),
            _ => None,
        }
    }

    pub fn label(self) -> Option<&'static str> {
        match self {
            Self::Waiting => Some("Waiting"),
            Self::Checking => Some("Checking"),
            Self::Asked => None,
            Self::ClosingSessions => Some("Closing Sessions"),
            Self::RemovingFolder => Some("Removing Folder"),
            Self::UpdatingList => Some("Updating List"),
        }
    }

    /// What a removal that failed here has already changed.
    pub fn removal_left(self) -> &'static str {
        match self {
            Self::Waiting | Self::Checking => "Nothing was deleted or closed. You can try again.",
            Self::Asked => "The Host did not report how far it came. Check the folder and its terminals, then try again.",
            Self::ClosingSessions => "Stopped while closing sessions: some may already be closed. The folder was not touched. You can try again.",
            Self::RemovingFolder => "Stopped while removing the folder: its sessions are closed and part of the folder may already be deleted. Try again to finish.",
            Self::UpdatingList => "The folder is deleted, but the list could not be updated. Refresh the projects.",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorktreeProgress {
    pub operation: WorktreeOperation,
    pub step: WorktreeStep,
    /// This Worktree and the total, when one request covers several.
    pub place: Option<(usize, usize)>,
    /// Why it stopped. The row keeps it until the user tries again.
    pub failure: Option<String>,
    /// An earlier attempt may already have deleted part of the folder.
    pub continued: bool,
}

impl WorktreeProgress {
    pub fn new(operation: WorktreeOperation, step: WorktreeStep) -> Self {
        Self { operation, step, place: None, failure: None, continued: false }
    }

    /// What a removal that stops here leaves behind, earlier attempts included.
    pub fn removal_left(&self) -> &'static str {
        match self.step {
            WorktreeStep::UpdatingList => self.step.removal_left(),
            _ if self.continued => WorktreeStep::RemovingFolder.removal_left(),
            step => step.removal_left(),
        }
    }

    pub fn is_running(&self) -> bool {
        self.failure.is_none()
    }

    /// Git may already have given up a folder it could not delete completely,
    /// so its checks cannot pass a second time. The Host decides then.
    pub fn continues_removal(&self) -> bool {
        self.operation == WorktreeOperation::Remove
            && self.failure.is_some()
            && (self.continued
                || matches!(self.step, WorktreeStep::Asked | WorktreeStep::RemovingFolder))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_removal_that_reached_the_folder_is_continued() {
        let mut progress = WorktreeProgress::new(WorktreeOperation::Remove, WorktreeStep::RemovingFolder);
        assert!(progress.is_running() && !progress.continues_removal());
        progress.failure = Some("in use".into());
        assert!(!progress.is_running() && progress.continues_removal());
        progress.step = WorktreeStep::ClosingSessions;
        assert!(!progress.continues_removal());
        // A retry that is refused early is still about the same folder.
        progress.step = WorktreeStep::Checking;
        assert_eq!(progress.removal_left(), WorktreeStep::Checking.removal_left());
        progress.continued = true;
        assert!(progress.continues_removal());
        assert_eq!(progress.removal_left(), WorktreeStep::RemovingFolder.removal_left());
        progress = WorktreeProgress { operation: WorktreeOperation::Sleep, step: WorktreeStep::RemovingFolder, ..progress };
        assert!(!progress.continues_removal());
    }

    #[test]
    fn an_unknown_step_of_a_newer_host_is_not_guessed() {
        assert_eq!(WorktreeStep::from_host("removingFolder"), Some(WorktreeStep::RemovingFolder));
        assert_eq!(WorktreeStep::from_host("polishing"), None);
        assert_eq!(WorktreeStep::Asked.label(), None);
    }
}
