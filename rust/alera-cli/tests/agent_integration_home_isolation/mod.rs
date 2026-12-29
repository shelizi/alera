#![allow(dead_code)]
use std::path::{Path, PathBuf};
use std::process::Command;

mod leftover_programs;

/// Read by `user_home.rs`, because Windows ignores HOME for the profile folder.
pub const TEST_HOME: &str = "ALERA_TEST_HOME";

/// Where the programs of these tests find "the user".
pub fn shared_test_home() -> PathBuf {
    let home = Path::new(env!("CARGO_TARGET_TMPDIR")).join("alera-test-home");
    let _ = std::fs::create_dir_all(&home);
    home
}

/// Every test starts `alera` through this.
///
/// A Host reconciles the agent-status integrations of whoever owns the home
/// directory: it installs the managed hooks for every enabled agent and strips
/// them for every disabled one. A test Host has all of them off, so it would
/// remove the hooks of the developer, also those in `~/.claude/settings.json`.
pub fn alera_command() -> Command {
    command_with_home(&shared_test_home())
}

/// The same with a home of its own, below the runtime directory of the test.
pub fn alera_command_with_isolated_home(runtime_dir: &Path) -> Command {
    command_with_home(&runtime_dir.join("agent-integration-home"))
}

fn command_with_home(home: &Path) -> Command {
    leftover_programs::end_with_this_test_process();
    let _ = std::fs::create_dir_all(home);
    let mut command = alera_core::child_process::windowless_command(env!("CARGO_BIN_EXE_alera"));
    for name in [TEST_HOME, "HOME", "USERPROFILE"] {
        command.env(name, home);
    }
    // These name the real folders when a test runs in a Terminal of Alera.
    for name in [
        "CLAUDE_CONFIG_DIR",
        "CODEX_HOME",
        "COPILOT_HOME",
        "GROK_HOME",
        "VIBE_HOME",
        "OPENCODE_CONFIG_DIR",
        "PI_CODING_AGENT_DIR",
        "AMP_CONFIG_DIR",
    ] {
        command.env_remove(name);
    }
    command
}
