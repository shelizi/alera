//! Cross-host task text stays off the launch command line.
//!
//! The fixed agent command is typed first. The task follows through the same
//! paste the terminal uses for a message, so a `.cmd` shim never reparses it
//! and PowerShell 5.1 never splits it into extra arguments.

pub(super) const PROMPT_NOT_DELIVERABLE: &str = "prompt_not_deliverable";
pub(super) const PROMPT_NOT_DELIVERABLE_MESSAGE: &str =
    "This Agent cannot receive work from another computer as terminal input, so it was not started.";

#[cfg(test)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PeerLaunchNote {
    pub shell: String,
    pub arguments: Vec<String>,
    pub command: String,
    pub task: Option<String>,
}

#[cfg(test)]
static PEER_LAUNCH_NOTE: std::sync::Mutex<Option<PeerLaunchNote>> = std::sync::Mutex::new(None);

#[cfg(test)]
pub(super) fn note_peer_launch(
    shell: &str,
    arguments: &[String],
    command: &str,
    task: Option<&str>,
) {
    *PEER_LAUNCH_NOTE.lock().expect("peer launch note") = Some(PeerLaunchNote {
        shell: shell.to_string(),
        arguments: arguments.to_vec(),
        command: command.to_string(),
        task: task.map(str::to_string),
    });
}

#[cfg(test)]
pub(super) fn take_peer_launch_note() -> Option<PeerLaunchNote> {
    PEER_LAUNCH_NOTE.lock().expect("peer launch note").take()
}
