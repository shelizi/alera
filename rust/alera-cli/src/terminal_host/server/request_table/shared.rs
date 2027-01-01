//! Everything else, from the desktop, the CLI and phones.
use super::super::request_route_policy::*;
use super::DesktopWait::*;
use super::{request, Request};

pub(super) const REQUESTS: &[Request] = &[
    request(
        "agent.interruptVerified",
        local_conflicting_deferred_job(DeferredJobRoute::Terminal(
            TerminalDeferredOperation::InterruptVerified,
        )),
    ),
    request("agent.terminateVerified", LOCAL_CONFLICT),
    // A dedicated RPC keeps old Hosts fail-closed: they do not know this
    // verb and therefore cannot silently ignore owner identity fields.
    request(
        "agent.writeVerified",
        local_conflicting_deferred_job(DeferredJobRoute::Terminal(
            TerminalDeferredOperation::WriteVerified,
        )),
    ),
    request("agentActivity.clear", MOBILE)
        .needs("mobileAgentActivityV1")
        .desktop_fields(&["items"])
        .desktop_name("clearAgentActivity")
        .desktop_waits(Short),
    request("agentActivity.list", MOBILE)
        .needs("mobileAgentActivityV1")
        .desktop_fields(&[])
        .desktop_name("agentActivity")
        .desktop_waits(Short),
    request("agentActivity.markRead", MOBILE)
        .needs("mobileAgentActivityV1")
        .desktop_fields(&["items"])
        .desktop_name("markAgentActivityRead")
        .desktop_waits(Short),
    request("agentActivity.markUnread", MOBILE)
        .needs("mobileAgentActivityV1")
        .desktop_fields(&["items"])
        .desktop_name("markAgentActivityUnread")
        .desktop_waits(Short),
    request("agentContext.get", LOCAL),
    request("agentContext.summarize", LOCAL),
    request(
        "agentHistory.clear",
        local_deferred(DeferredReadRoute::AgentHistoryClear),
    ),
    request("agentHistory.locateExact", LOCAL),
    request("agentHistory.messages", LOCAL),
    request("agentHistory.resumeExact", LOCAL_CONFLICT),
    // Desktop-local routes remain local; authenticated mobile uses its
    // dedicated, redacted history projection.
    request(
        "agentHistory.search",
        local_deferred(DeferredReadRoute::AgentHistorySearch),
    ),
    request("agentPresence.list", MOBILE),
    request("agentProfile.launch", MOBILE),
    request("agentProfile.launchIdempotent", MOBILE).needs("agentProfileLaunchIdempotencyV1"),
    request("agentProfile.list", MOBILE),
    request(
        "agentQuota.consumeCodexResetCredit",
        mobile_deferred_job(DeferredJobRoute::AgentQuota(
            AgentQuotaOperation::ConsumeCodexResetCredit,
        )),
    )
    .needs("codexResetCreditsV1"),
    request(
        "agentQuota.fetchClaudeTui",
        mobile_deferred_job(DeferredJobRoute::AgentQuota(
            AgentQuotaOperation::FetchClaudeTui,
        )),
    )
    .needs("agentQuotaClaudeTuiV1"),
    request("agentQuota.history", MOBILE),
    request("agentQuota.restoreForecast", LOCAL),
    request(
        "agentQuota.snapshot",
        mobile_deferred_job(DeferredJobRoute::AgentQuota(
            AgentQuotaOperation::QuotaSnapshot,
        )),
    )
    .needs("mobileAgentQuotaV1"),
    request(
        "agentSkill.install",
        mobile_deferred_job(DeferredJobRoute::AgentSkill(AgentSkillOperation::Install)),
    )
    .needs("mobileHostToolsV1"),
    request(
        "agentUsage.nativeProfiles",
        local_deferred_job(DeferredJobRoute::AgentQuota(
            AgentQuotaOperation::NativeUsageProfiles,
        )),
    )
    .desktop_fields(&["days", "includeModels"])
    .desktop_name("usageProfiles")
    .desktop_waits(Usage),
    request(
        "agentUsage.snapshot",
        mobile_deferred_job(DeferredJobRoute::AgentQuota(
            AgentQuotaOperation::UsageSnapshot,
        )),
    ),
    request(
        "aiDictation.nativeTranscribe",
        local_deferred_job(DeferredJobRoute::AiDictation(
            AiDictationOperation::NativeRemoteTranscribe,
        )),
    ),
    request(
        "aiDictation.transcribe",
        local_deferred_job(DeferredJobRoute::AiDictation(
            AiDictationOperation::LocalTranscribe,
        )),
    ),
    request(
        "aiText.agentTitle.generate",
        mobile_deferred_job(DeferredJobRoute::AiText(AiTextOperation::AgentTitle)),
    )
    .needs("aiTextAgentTitleV1"),
    request(
        "aiText.agentWorkReport.testModel",
        local_deferred_job(DeferredJobRoute::AiText(AiTextOperation::TestSummaryModel)),
    ),
    request("aiText.cancel", MOBILE),
    request(
        "aiText.models.discover",
        local_deferred_job(DeferredJobRoute::AiText(AiTextOperation::DiscoverModels)),
    ),
    request(
        "aiText.nativeSpeech.generate",
        local_deferred_job(DeferredJobRoute::AiText(
            AiTextOperation::NativeSpeechMessage,
        )),
    ),
    request(
        "aiText.speechMessage.generate",
        mobile_deferred_job(DeferredJobRoute::AiText(AiTextOperation::SpeechMessage)),
    )
    .needs("aiTextSpeechMessageV1"),
    request(
        "aiText.workspaceIdentity.generate",
        mobile_deferred_job(DeferredJobRoute::AiText(AiTextOperation::WorkspaceIdentity)),
    )
    .needs("aiTextWorkspaceIdentityV1"),
    request("automation.approve", MOBILE_CONFLICT).needs("automationsV1"),
    request("automation.cancel", MOBILE).needs("automationsV1"),
    request("automation.complete", MOBILE).needs("automationsV1"),
    request("automation.context", MOBILE).needs("automationsV1"),
    request("automation.export", MOBILE).needs("automationsV1"),
    request("automation.extend", MOBILE).needs("automationsV1"),
    request("automation.heartbeat", MOBILE).needs("automationsV1"),
    request("automation.import", MOBILE_CONFLICT).needs("automationsV1"),
    request("automation.list", MOBILE).needs("automationsV1"),
    request("automation.pause", MOBILE).needs("automationsV1"),
    request(
        "automation.policy",
        mobile_conditional_deferred(ConditionalDeferredRoute::AutomationPolicyShow),
    )
    .needs("automationsV1"),
    request("automation.purge", MOBILE).needs("automationsV1"),
    request("automation.restore", MOBILE_CONFLICT).needs("automationsV1"),
    request("automation.resume", MOBILE_CONFLICT).needs("automationsV1"),
    request("automation.runNow", MOBILE_CONFLICT).needs("automationsV1"),
    request("automation.runShow", MOBILE).needs("automationsV1"),
    request("automation.runs", MOBILE).needs("automationsV1"),
    request("automation.show", MOBILE).needs("automationsV1"),
    request("automation.tags", MOBILE).needs("automationsV1"),
    request("automation.templates", MOBILE).needs("automationsV1"),
    request("automation.trash", MOBILE).needs("automationsV1"),
    request("automation.upsert", MOBILE_CONFLICT).needs("automationsV1"),
    request("automation.wait", MOBILE).needs("automationsV1"),
    request(
        "cliRegistration.install",
        mobile_deferred_job(DeferredJobRoute::CliRegistration(
            CliRegistrationOperation::Install,
        )),
    )
    .needs("mobileHostToolsV1"),
    request(
        "cliRegistration.status",
        mobile_deferred_job(DeferredJobRoute::CliRegistration(
            CliRegistrationOperation::Status,
        )),
    )
    .needs("mobileHostToolsV1"),
    request("codex.apps.list", LOCAL),
    request("codex.collaborationModes.list", LOCAL),
    request("codex.model.list", LOCAL),
    request("codex.session.history", LOCAL),
    request("codex.session.list", LOCAL),
    request("codex.skills.list", LOCAL),
    request("codex.thread.history", LOCAL),
    request("codex.thread.items.list", LOCAL),
    request("codex.thread.list", LOCAL),
    request("codex.thread.snapshot", LOCAL),
    request("codex.thread.turns.list", LOCAL),
    request("codex.threads.list", LOCAL),
    request("codex.turn.interrupt", LOCAL),
    request("configuration.apply", MOBILE).needs("configurationSyncV1"),
    request("configuration.published", MOBILE).needs("configurationSyncV1"),
    request("configuration.snapshot", MOBILE).needs("configurationSyncV1"),
    request("configuration.transfer.cancel", MOBILE).needs("configurationSyncV1"),
    request("configuration.transfer.chunk", MOBILE).needs("configurationSyncV1"),
    request("configuration.transfer.commit", MOBILE).needs("configurationSyncV1"),
    request("configuration.transfer.read", MOBILE).needs("configurationSyncV1"),
    request("configuration.transfer.start", MOBILE).needs("configurationSyncV1"),
    request("createOrAttach", LOCAL_CONFLICT),
    request(
        "desktopSettings.get",
        local_deferred(DeferredReadRoute::DesktopSettingsGet),
    ),
    request("detach", MOBILE),
    request(
        "gitFavorites.forDirectory",
        local_deferred(DeferredReadRoute::GitFavoritesForDirectory),
    ),
    request(
        "gitFavorites.forWorkspace",
        local_deferred(DeferredReadRoute::GitFavoritesForWorkspace),
    ),
    request(
        "gitFavorites.get",
        local_deferred(DeferredReadRoute::GitFavoritesGet),
    ),
    request(
        "host.restart",
        RequestRoutePolicy {
            mobile_allowed: true,
            post_response: PostResponseAction::Restart,
            ..LOCAL
        },
    )
    .needs("runtimeHostRestartV1"),
    request(
        "host.shutdown",
        RequestRoutePolicy {
            post_response: PostResponseAction::Shutdown,
            ..LOCAL
        },
    ),
    request(
        "hostDirectory.list",
        mobile_deferred(DeferredReadRoute::HostDirectoryList),
    )
    .needs("mobileProjectManagementV1"),
    request("hostDirectory.roots", MOBILE).needs("mobileProjectManagementV1"),
    request("languageNavigation.local.apply", LOCAL_CONFLICT),
    request("languageNavigation.local.review", LOCAL),
    request("languageNavigation.local.snapshot", LOCAL),
    request("layout.find", MOBILE),
    request("layout.remove", LOCAL_CONFLICT),
    request("layout.upsert", LOCAL_CONFLICT),
    request("linkedReview.find", MOBILE),
    request("linkedReview.remove", LOCAL_CONFLICT),
    request("linkedReview.upsert", LOCAL_CONFLICT),
    request(
        "mobile.agent.interruptVerified",
        mobile_conflicting_deferred_job(DeferredJobRoute::Terminal(
            TerminalDeferredOperation::MobileInterruptVerified,
        )),
    )
    .needs("mobileAgentInterruptV1"),
    request(
        "mobile.agent.steerVerified",
        mobile_conflicting_deferred_job(DeferredJobRoute::Terminal(
            TerminalDeferredOperation::MobileSteerVerified,
        )),
    )
    .needs("mobileAgentSteerV1"),
    request("mobile.agentContext.get", MOBILE).needs("mobileAgentContextV1"),
    request("mobile.agentContext.summarize", MOBILE_CONFLICT).needs("mobileAgentContextV1"),
    request("mobile.agentHistory.access", MOBILE).needs("mobileAgentHistoryV1"),
    request("mobile.agentHistory.locate", MOBILE).needs("mobileAgentHistoryRecoveryV1"),
    request("mobile.agentHistory.preview", MOBILE).needs("mobileAgentHistoryV1"),
    request("mobile.agentHistory.resume", MOBILE_CONFLICT).needs("mobileAgentHistoryRecoveryV1"),
    request("mobile.agentHistory.search", MOBILE).needs("mobileAgentHistoryV1"),
    request(
        "mobile.agentTerminal.catalog",
        mobile_deferred(DeferredReadRoute::MobileAgentTerminalCatalog),
    )
    .needs("mobileAgentTerminalV1"),
    request("mobile.agentTerminal.open", MOBILE).needs("mobileAgentTerminalV1"),
    request("mobile.agentTerminal.receipt", MOBILE).needs("mobileAgentTerminalReceiptV1"),
    request("mobile.aiDictation.cancel", MOBILE).needs("aiDictationV1"),
    request("mobile.aiDictation.capabilities", MOBILE).needs("aiDictationBackendsV3"),
    request(
        "mobile.aiDictation.transcribe",
        mobile_deferred_job(DeferredJobRoute::AiDictation(
            AiDictationOperation::MobileTranscribe,
        )),
    )
    .needs("aiDictationModelsV2"),
    request("mobile.cloudEnrollment.create", MOBILE).needs("mobileCloudEnrollmentV1"),
    request("mobile.cloudSubscriptions.refresh", MOBILE).needs("mobileCloudEnrollmentV1"),
    request("mobile.desktopNavigation.request", MOBILE_CONFLICT).needs("mobileDesktopNavigationV1"),
    request("mobile.desktopNavigation.status", MOBILE).needs("mobileDesktopNavigationV1"),
    request("mobile.desktopNavigation.windows", MOBILE).needs("mobileDesktopNavigationV1"),
    request("mobile.gitFavorites.compareAndSet", MOBILE_CONFLICT)
        .needs("mobileProjectGitFavoritesV1"),
    request("mobile.gitFavorites.get", MOBILE).needs("mobileProjectGitFavoritesV1"),
    request("mobile.relayAuthorization.renew", MOBILE).needs("relayAuthorizationRenewalV1"),
    request("mobile.runtimeSettings.get", MOBILE).needs("mobilePortableSettingsV1"),
    request(
        "mobile.runtimeSettings.update",
        mobile_conditional_deferred(ConditionalDeferredRoute::RuntimeSettingsUpdate(
            RuntimeSettingsUpdateSurface::Mobile,
        )),
    )
    .needs("mobilePortableSettingsV1"),
    request(
        "mobile.status.get",
        mobile_conditional_deferred(ConditionalDeferredRoute::MobileNetworkSnapshot),
    ),
    request("mobile.tab.pin.cas", MOBILE_CONFLICT).needs("mobileTabPinV1"),
    request("mobile.terminalModel.cancel", MOBILE_CONFLICT),
    request("mobile.terminalModel.get", MOBILE),
    request("mobile.terminalModel.switch", MOBILE_CONFLICT),
    request(
        "mobile.workspace.checkoutRemoteBranch",
        serialized_mobile(SerializedRuntimeMutation::CheckoutRemoteBranch),
    )
    .needs("mobileWorkspaceGitRemoteCheckoutV1"),
    request(
        "mobile.workspace.switchBranch",
        serialized_mobile(SerializedRuntimeMutation::SwitchWorkspaceBranch),
    )
    .needs("mobileWorkspaceBranchSwitchV1"),
    request("orchestration.agentSpawn", LOCAL_CONFLICT),
    request("orchestration.dispatch", LOCAL_CONFLICT),
    request("orchestration.dispatchAccept", LOCAL_CONFLICT),
    request("orchestration.run", LOCAL_CONFLICT),
    request("orchestration.taskRecover", LOCAL_CONFLICT),
    request("orchestration.terminalPrune", LOCAL_CONFLICT),
    request(
        "project.branches.list",
        mobile_deferred(DeferredReadRoute::ProjectBranchesList),
    ),
    request("project.clone.cancel", MOBILE).needs("mobileProjectManagementV1"),
    request("project.clone.list", MOBILE).needs("mobileProjectManagementV1"),
    request("project.clone.start", MOBILE).needs("mobileProjectManagementV1"),
    request(
        "project.list",
        mobile_deferred(DeferredReadRoute::ProjectList),
    ),
    request(
        "project.register",
        mobile_conflicting_deferred_write(DeferredWriteRoute::ProjectRegister),
    )
    .needs("mobileProjectManagementV1"),
    request(
        "project.remove",
        serialized_mobile(SerializedRuntimeMutation::RemoveProject),
    )
    .needs("mobileProjectManagementV1"),
    request("project.remove.preview", MOBILE).needs("mobileProjectManagementV1"),
    request("project.rename", MOBILE_CONFLICT).needs("mobileProjectManagementV1"),
    request("project.upsert", LOCAL_CONFLICT),
    request(
        "projectConfig.effective",
        mobile_deferred(DeferredReadRoute::ProjectConfigEffective),
    )
    .needs("mobileProjectManagementV1"),
    request("projectConfig.remove", MOBILE_CONFLICT).needs("mobileProjectManagementV1"),
    request("projectConfig.upsert", MOBILE_CONFLICT).needs("mobileProjectManagementV1"),
    request("resize", MOBILE),
    request(
        "runtimeSettings.get",
        local_deferred(DeferredReadRoute::RuntimeSettingsGet),
    ),
    request(
        "runtimeSettings.update",
        conditional_deferred(ConditionalDeferredRoute::RuntimeSettingsUpdate(
            RuntimeSettingsUpdateSurface::Local,
        )),
    ),
    request("setOutputPaused", MOBILE),
    request("status.get", MOBILE),
    request("tab.find", MOBILE),
    request("tab.list", MOBILE),
    request("tab.pin.cas", LOCAL_CONFLICT),
    request(
        "tab.pin.list",
        local_deferred(DeferredReadRoute::TabPinList),
    ),
    request(
        "tab.remove",
        serialized_mobile(SerializedRuntimeMutation::RemoveTab),
    )
    .needs("mobileWorkspaceMutations"),
    request(
        "tab.removeForWorkspace",
        serialized_local(SerializedRuntimeMutation::RemoveWorkspaceTabs),
    ),
    request("tab.rename", MOBILE_CONFLICT).needs("mobileTabRenameV1"),
    request("tab.scratch.ensure", LOCAL_CONFLICT),
    request("tab.scratch.remove", LOCAL_CONFLICT),
    request("tab.scratch.rename", LOCAL_CONFLICT),
    request("tab.scratch.write", LOCAL_CONFLICT),
    request("tab.title.cas", LOCAL_CONFLICT),
    request("tab.title.generate", LOCAL_CONFLICT),
    request("tab.transfer", LOCAL_CONFLICT),
    request("tab.upsert", LOCAL_CONFLICT),
    request("tab.useAutomaticTitle", MOBILE_CONFLICT).needs("automaticTabTitleV1"),
    request("terminal.attach", MOBILE_CONFLICT),
    request("terminal.create", MOBILE_CONFLICT),
    request("terminal.createDesktopShell", LOCAL_CONFLICT),
    request("terminal.driver.list", MOBILE),
    request("terminal.ensureInitial", LOCAL_CONFLICT),
    request("terminal.externalAttach.inspect", LOCAL_CONFLICT),
    request("terminal.externalAttach.read", LOCAL),
    request("terminal.externalAttach.resize", LOCAL_CONFLICT),
    request(
        "terminal.externalAttach.write",
        local_conflicting_deferred_job(DeferredJobRoute::Terminal(
            TerminalDeferredOperation::WriteExternalAttach,
        )),
    ),
    request("terminal.historyPage", MOBILE).needs("mobileTerminalHistoryPageV1"),
    request("terminal.observeExisting", LOCAL_CONFLICT),
    request(
        "terminal.pulse.configure",
        local_conflicting_deferred_job(DeferredJobRoute::Terminal(
            TerminalDeferredOperation::PulseConfigure,
        )),
    ),
    request("terminal.recoverExistingWorker", LOCAL_CONFLICT),
    request("terminal.resizeObserved", LOCAL_CONFLICT),
    request("terminal.restart", MOBILE_CONFLICT).needs("terminalRestartV1"),
    request(
        "terminal.writeObserved",
        local_conflicting_deferred_job(DeferredJobRoute::Terminal(
            TerminalDeferredOperation::WriteObserved,
        )),
    ),
    request("terminalModel.cancel", LOCAL),
    request("terminalModel.get", LOCAL),
    request("terminalModel.switch", LOCAL),
    request("terminate", MOBILE_CONFLICT),
    request("workbenchViewPrefs.get", MOBILE),
    request("workbenchViewPrefs.update", MOBILE_CONFLICT),
    request(
        "workspace.archive",
        serialized_mobile(SerializedRuntimeMutation::ArchiveWorkspace),
    )
    .needs("mobileWorkspaceArchiveV1"),
    request("workspace.autoArchiveIdle", LOCAL_CONFLICT),
    request(
        "workspace.createManaged",
        mobile_conflicting_deferred_job(DeferredJobRoute::Workspace(
            WorkspaceDeferredOperation::CreateManaged,
        )),
    )
    .needs("mobileWorkspaceMutations"),
    request("workspace.find", MOBILE),
    request("workspace.list", MOBILE),
    request(
        "workspace.listAll",
        mobile_deferred(DeferredReadRoute::WorkspaceListAll),
    ),
    request(
        "workspace.remove",
        serialized_local(SerializedRuntimeMutation::RemoveWorkspace),
    ),
    request(
        "workspace.removeForProject",
        serialized_local(SerializedRuntimeMutation::RemoveProjectWorkspaces),
    ),
    request(
        "workspace.removeManaged",
        serialized_mobile(SerializedRuntimeMutation::RemoveManagedWorkspace),
    )
    .needs("mobileWorkspaceMutations"),
    request(
        "workspace.removeManagedClean",
        serialized_local(SerializedRuntimeMutation::RemoveManagedWorkspace),
    ),
    request("workspace.rename", MOBILE_CONFLICT),
    request(
        "workspace.repositoryWebUrl",
        mobile_deferred(DeferredReadRoute::WorkspaceRepositoryWebUrl),
    ),
    request(
        "workspace.runSetup",
        local_conflicting_deferred_job(DeferredJobRoute::Workspace(
            WorkspaceDeferredOperation::RunSetup,
        )),
    ),
    request("workspace.setArchived", MOBILE_CONFLICT).needs("mobileWorkspaceArchiveV1"),
    request("workspace.setPinned", MOBILE_CONFLICT).needs("mobileWorkspaceMutations"),
    request(
        "workspace.sleep",
        serialized_mobile(SerializedRuntimeMutation::SleepWorkspace),
    )
    .needs("mobileWorkspaceMutations"),
    request(
        "workspace.storageImpact",
        mobile_deferred_job(DeferredJobRoute::Workspace(
            WorkspaceDeferredOperation::StorageImpact,
        )),
    ),
    request(
        "workspace.switchBranch",
        serialized_local(SerializedRuntimeMutation::SwitchWorkspaceBranch),
    ),
    request("workspace.upsert", LOCAL_CONFLICT),
    request("workspaceActivity.remove", LOCAL_CONFLICT),
    request("workspaceActivity.upsertAll", LOCAL_CONFLICT),
    request("workspaceCascade.preview", MOBILE),
    request("workspaceRelation.link", MOBILE_CONFLICT).needs("mobileWorkspaceMutations"),
    request("workspaceRelation.list", MOBILE),
    request("workspaceRelation.unlink", MOBILE_CONFLICT).needs("mobileWorkspaceMutations"),
    request("workspaceSection.create", MOBILE_CONFLICT).needs("workspaceSectionsV1"),
    request(
        "workspaceSection.list",
        mobile_deferred(DeferredReadRoute::WorkspaceSectionList),
    )
    .needs("workspaceSectionsV1"),
    request("workspaceSection.remove", MOBILE_CONFLICT).needs("workspaceSectionsV1"),
    request("workspaceSection.setForWorkspace", MOBILE_CONFLICT).needs("workspaceSectionsV1"),
    request(
        "workspaceSidebar.snapshot",
        mobile_coalesced_read(CoalescedReadRoute::WorkspaceSidebarSnapshot),
    )
    .needs("mobileWorkspaceSidebarParityV1"),
    request("workspaceTag.assign", LOCAL_CONFLICT),
    request("workspaceTag.create", MOBILE_CONFLICT),
    request(
        "workspaceTag.list",
        mobile_deferred(DeferredReadRoute::WorkspaceTagList),
    ),
    request("workspaceTag.remove", MOBILE_CONFLICT),
    request("workspaceTag.setForWorkspace", MOBILE_CONFLICT),
    request("workspaceTag.unassign", LOCAL_CONFLICT),
    request("workspaceTag.upsert", LOCAL_CONFLICT),
    request(
        "write",
        mobile_conflicting_deferred_job(DeferredJobRoute::Terminal(
            TerminalDeferredOperation::Write,
        )),
    ),
];
