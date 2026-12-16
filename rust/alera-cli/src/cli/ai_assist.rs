use super::{OutputArgs, RuntimeDirArgs};
use clap::{Args, Subcommand};

#[derive(Debug, Args)]
pub struct AiAssistCommand {
    #[command(flatten)]
    pub runtime: RuntimeDirArgs,
    #[command(flatten)]
    pub output: OutputArgs,
    /// Required: connect only to a running authenticated Host.
    #[arg(long = "no-start", required = true)]
    pub no_start: bool,
    #[command(subcommand)]
    pub action: AiAssistAction,
}

#[derive(Debug, Subcommand)]
pub enum AiAssistAction {
    ReadingDiff {
        #[arg(long)] expected_revision: i64,
        #[arg(long, required = true)] confirm: bool,
    },
    /// Generate a draft from a preapproved staged HEAD/index snapshot.
    #[command(name = "commit-message")]
    CommitMessage(AiCommitMessageArgs),
    /// Read the reviewed, redacted Native AI Assist settings projection.
    #[command(name = "settings")]
    Settings,
    /// Apply one explicit settings edit using framed stdin and Host revision CAS.
    #[command(name = "settings-edit")]
    SettingsEdit { #[arg(long)] expected_revision: i64 },
    /// Test the saved work-report model with a synthetic prompt; consumes model quota.
    #[command(name = "summary-model-test")]
    SummaryModelTest {
        #[arg(long, required = true)]
        confirm_test: bool,
    },
    /// List enabled Classic text actions (labels only, never prompts).
    #[command(name = "text-actions")]
    TextActions,
    /// Read only the versioned Text Actions configuration for the settings UI.
    #[command(name = "text-actions-settings")]
    TextActionsSettings,
    /// Apply one explicit edit to the reviewed Host revision via framed stdin.
    #[command(name = "text-actions-edit")]
    TextActionsEdit { #[arg(long)] expected_revision: i64 },
    /// Run one configured text action using a bounded framed stdin selection.
    #[command(name = "text-action")]
    TextAction { #[arg(long)] action_id: String },
}

#[derive(Debug, Args)]
pub struct AiCommitMessageArgs {
    #[arg(long, value_name = "workspace-path")]
    pub workspace: std::path::PathBuf,
    /// Local branch shown during the Native preview, guarding same-HEAD switches.
    #[arg(long = "expected-branch")]
    pub expected_branch: String,
    /// Exact HEAD object shown during the Native preview.
    #[arg(long = "expected-head")]
    pub expected_head: String,
    /// Exact index tree shown during the Native preview.
    #[arg(long = "expected-index")]
    pub expected_index: String,
}
