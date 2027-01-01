//! What clients of every version read about this Host. The names are written out
//! here, so renaming, moving or dropping one of them fails.
use std::collections::HashMap;

use serde_json::{json, Value};

use super::super::actor_test_harness::test_actor;
use crate::terminal_host::control_file::write_control_file;

const CONTROL_FILE: [&str; 56] = [
    "configurationSyncV1",
    "leadSettingsSyncV1",
    "automaticTabTitleV1",
    "sharedScratchTabsV1",
    "runtimeStore",
    "aleraAccountV1",
    "cloudPushNotificationsV1",
    "sshTargetBootstrap",
    "managedWorkspaceLifecycle",
    "mobileCompanionAccess",
    "mobileNetBirdGatewayV1",
    "mobileCloudEnrollmentV1",
    "mobileWorkspaceMutations",
    "mobileProjectManagementV1",
    "workspaceSectionsV1",
    "mobileWorkspaceSidebarParityV1",
    "mobileTabRenameV1",
    "mobileTerminalTitlesV1",
    "mobilePortableSettingsV1",
    "mobileAgentQuotaV1",
    "agentQuotaClaudeTuiV1",
    "mobileHostToolsV1",
    "orchestration",
    "orchestrationAgentProfilesV1",
    "orchestrationAgentProfileOrderingV1",
    "orchestrationAgentProfileRemovalV1",
    "orchestrationManagedAgentProfilesV1",
    "aiTextWorkspaceIdentityV1",
    "aiTextAgentTitleV1",
    "aiTextSpeechMessageV1",
    "aiDictationRemoteProvidersV1",
    "agentProfilePromptLaunchV1",
    "agentProfileLaunchIdempotencyV1",
    "mobileAgentTerminalV1",
    "mobileAgentTerminalReceiptV1",
    "desktopAgentExecutablesV1",
    "orchestrationAssumeAgentV1",
    "orchestrationTerminalInspectionV1",
    "orchestrationWaitV1",
    "orchestrationRunPolicyV1",
    "terminalDeferredInputV1",
    "terminalDriverPresence",
    "terminalRestartV1",
    "terminalPulseV1",
    "runtimeHostLifecycleV1",
    "runtimeHostRestartV1",
    "runtimeAgentStatusV1",
    "binaryFrames",
    "resourceMonitorV1",
    "botWorkV1",
    "roomsV1",
    "agentActivityV1",
    "workspaceRemovalRequiresCleanV1",
    "workspaceRemovalBranchChoiceV1",
    "automationsV1",
    "externalAgentsV1",
];

const STATUS: [&str; 60] = [
    "configurationSyncV1",
    "leadSettingsSyncV1",
    "automaticTabTitleV1",
    "sharedScratchTabsV1",
    "runtimeStore",
    "aleraAccountV1",
    "cloudPushNotificationsV1",
    "sshTargetBootstrap",
    "managedWorkspaceLifecycle",
    "mobileCompanionAccess",
    "mobileNetBirdGatewayV1",
    "mobileCloudEnrollmentV1",
    "mobileWorkspaceMutations",
    "mobileProjectManagementV1",
    "workspaceSectionsV1",
    "mobileWorkspaceSidebarParityV1",
    "mobileTabRenameV1",
    "mobileTerminalTitlesV1",
    "mobilePortableSettingsV1",
    "mobileAgentQuotaV1",
    "agentQuotaClaudeTuiV1",
    "codexResetCreditsV1",
    "mobileHostToolsV1",
    "mobilePromptImageUploadV1",
    "orchestration",
    "orchestrationAgentProfilesV1",
    "orchestrationAgentProfileOrderingV1",
    "orchestrationAgentProfileRevisionsV1",
    "orchestrationAgentProfileRemovalV1",
    "orchestrationManagedAgentProfilesV1",
    "aiTextWorkspaceIdentityV1",
    "aiTextAgentTitleV1",
    "aiTextSpeechMessageV1",
    "aiDictationRemoteProvidersV1",
    "agentProfilePromptLaunchV1",
    "agentProfileLaunchIdempotencyV1",
    "mobileAgentTerminalV1",
    "mobileAgentTerminalReceiptV1",
    "desktopAgentExecutablesV1",
    "orchestrationAssumeAgentV1",
    "orchestrationTerminalInspectionV1",
    "orchestrationWaitV1",
    "orchestrationRunPolicyV1",
    "terminalDeferredInputV1",
    "terminalDriverPresence",
    "terminalRestartV1",
    "terminalPulseV1",
    "runtimeHostLifecycleV1",
    "runtimeHostRestartV1",
    "runtimeAgentStatusV1",
    "resourceMonitorV1",
    "botWorkV1",
    "roomsV1",
    "agentActivityV1",
    "workspaceRemovalRequiresCleanV1",
    "workspaceRemovalBranchChoiceV1",
    "shellEnvironmentReloadV1",
    "hostDiagnosticsLogsV1",
    "automationsV1",
    "externalAgentsV1",
];

#[test]
fn the_control_file_names_the_same_capabilities_as_before() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("host.json");
    write_control_file(&path, 1, "token", false).unwrap();
    let control: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(
        control["runtimeCapabilities"],
        json!(CONTROL_FILE.as_slice())
    );
}

#[tokio::test]
async fn the_status_names_the_same_capabilities_as_before() {
    let dir = tempfile::tempdir().unwrap();
    let actor = test_actor(&dir, HashMap::new(), HashMap::new()).await;
    let status = actor.host_status_payload();
    assert_eq!(status["runtimeCapabilities"], json!(STATUS.as_slice()));
}

/// Six names are in only one of the two places. A new difference has to be a
/// decision, not a forgotten line.
#[test]
fn only_the_known_capabilities_differ_between_the_two() {
    let missing_in = |names: &[&'static str], other: &[&'static str]| -> Vec<&'static str> {
        (names.iter().filter(|name| !other.contains(name)))
            .copied()
            .collect()
    };
    assert_eq!(missing_in(&CONTROL_FILE, &STATUS), ["binaryFrames"]);
    assert_eq!(
        missing_in(&STATUS, &CONTROL_FILE),
        [
            "codexResetCreditsV1",
            "mobilePromptImageUploadV1",
            "orchestrationAgentProfileRevisionsV1",
            "shellEnvironmentReloadV1",
            "hostDiagnosticsLogsV1",
        ]
    );
}
