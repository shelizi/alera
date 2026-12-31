//! What only the GPUI app asks through its management relay. A phone is refused.
use super::DesktopWait::*;
use super::{desktop, Request};

pub(super) const REQUESTS: &[Request] = &[
    desktop("desktopSettings.nativeLocalBackup", &[])
        .desktop_name("localConfigurationBackup")
        .desktop_waits(Short),
    desktop("managementAgent.botWork", &["botId"]),
    desktop("managementAgent.checkRemoteWork", &["assignmentId"]),
    desktop(
        "managementAgent.closeRoomWorker",
        &["assignmentId", "confirmed"],
    ),
    desktop("managementAgent.preferences", &[]),
    desktop(
        "managementAgent.probeProvider",
        &["provider", "expectedRevision"],
    ),
    desktop("managementAgent.providers", &[]),
    desktop("managementAgent.remoteProjects", &["refresh"]),
    desktop("managementAgent.reopenRoomWorker", &["assignmentId"]).desktop_waits(Long),
    desktop("managementAgent.setBotWorkPaused", &["botId", "paused"]),
    desktop(
        "managementAgent.setPreferences",
        &["expectedRevision", "preferences"],
    ),
    desktop(
        "managementAgent.setSessionInstructions",
        &["managementSessionId", "botId", "name", "purpose"],
    )
    .desktop_of_session(),
    desktop(
        "managementAgent.startRemoteRoomWorker",
        &[
            "messageId",
            "runtimeId",
            "projectId",
            "workspaceId",
            "profileId",
            "text",
            "attachments",
        ],
    )
    .desktop_waits(Long),
    desktop(
        "orchestration.nativeExecutionPlans",
        &["workspace", "includeStages", "includeReview"],
    )
    .desktop_name("executionPlans"),
    desktop(
        "resources.nativeTerminalClaims",
        &["workspace", "tabId", "sessionId"],
    )
    .desktop_name("terminalClaims")
    .desktop_waits(Short),
];
