use super::request_table::find_request;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RuntimeMutationPolicy {
    Available,
    Conflicts,
    Serialized(SerializedRuntimeMutation),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum SerializedRuntimeMutation {
    RemoveProject,
    RemoveWorkspace,
    RemoveProjectWorkspaces,
    RemoveManagedWorkspace,
    SwitchWorkspaceBranch,
    CheckoutRemoteBranch,
    RemoveTab,
    RemoveWorkspaceTabs,
    SleepWorkspace,
    ArchiveWorkspace,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PostResponseAction {
    None,
    Restart,
    Shutdown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum DeferredReadRoute {
    MobileAgentTerminalCatalog,
    ProjectConfigEffective,
    ProjectBranchesList,
    WorkspaceRepositoryWebUrl,
    HostDirectoryList,
    AgentHistorySearch,
    AgentHistoryClear,
    DesktopSettingsGet,
    RuntimeSettingsGet,
    GitFavoritesGet,
    GitFavoritesForWorkspace,
    GitFavoritesForDirectory,
    ProjectList,
    WorkspaceListAll,
    WorkspaceSectionList,
    WorkspaceTagList,
    TabPinList,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum DeferredWriteRoute {
    ProjectRegister,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum CoalescedReadRoute {
    WorkspaceSidebarSnapshot,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum CliRegistrationOperation {
    Status,
    Install,
}

impl CliRegistrationOperation {
    pub(super) const fn request_type(self) -> &'static str {
        match self {
            Self::Status => "cliRegistration.status",
            Self::Install => "cliRegistration.install",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum AgentQuotaOperation {
    QuotaSnapshot,
    UsageSnapshot,
    NativeUsageProfiles,
    FetchClaudeTui,
    ConsumeCodexResetCredit,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum AiTextOperation {
    AgentTitle,
    WorkspaceIdentity,
    SpeechMessage,
    NativeSpeechMessage,
    DiscoverModels,
    TestSummaryModel,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum AiDictationOperation {
    LocalTranscribe,
    NativeRemoteTranscribe,
    MobileTranscribe,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum WorkspaceDeferredOperation {
    CreateManaged,
    RunSetup,
    StorageImpact,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum TerminalDeferredOperation {
    Write,
    WriteVerified,
    InterruptVerified,
    MobileInterruptVerified,
    MobileSteerVerified,
    WriteObserved,
    WriteExternalAttach,
    PulseConfigure,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum AgentSkillOperation {
    Install,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RuntimeSettingsUpdateSurface {
    Local,
    Mobile,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RequestHandlerFamily {
    Core,
    Configuration,
    Automation,
    Orchestration,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum EarlyDeferredRoute {
    ConfigurationCloud,
    AccountCloud,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ConditionalDeferredRoute {
    RuntimeSettingsUpdate(RuntimeSettingsUpdateSurface),
    AutomationPolicyShow,
    MobileNetworkSnapshot,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum DeferredJobRoute {
    CliRegistration(CliRegistrationOperation),
    AgentQuota(AgentQuotaOperation),
    AiText(AiTextOperation),
    AiDictation(AiDictationOperation),
    Workspace(WorkspaceDeferredOperation),
    Terminal(TerminalDeferredOperation),
    AgentSkill(AgentSkillOperation),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MobilePromptImageOperation {
    Start,
    Chunk,
    Complete,
    Cancel,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MobilePromptFileOperation {
    Start,
    Chunk,
    Complete,
    Cancel,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MobileWorkspaceFileOperation {
    QuickOpenStart,
    QuickOpenSearch,
    WorkspaceContentSearch,
    WorkspaceContentStart,
    WorkspaceContentNext,
    WorkspaceFilenameStart,
    WorkspaceFilenameNext,
    WorkspaceWatchStart,
    WorkspaceDirectoryList,
    WorkspaceEntryDetails,
    WorkspaceDirectoryCreate,
    WorkspaceFileRead,
    WorkspaceLanguageStatus,
    WorkspaceLanguageNavigate,
    WorkspaceImagePreview,
    WorkspaceMediaPreview,
    WorkspaceFileWrite,
    WorkspaceFileCreate,
    WorkspaceUploadReview,
    WorkspaceUploadStart,
    WorkspaceUploadChunk,
    WorkspaceUploadComplete,
    WorkspaceUploadCancel,
    WorkspaceZipInspect,
    WorkspaceZipReview,
    WorkspaceZipExtract,
    WorkspaceZipCreateReview,
    WorkspaceZipCreate,
    WorkspaceFileRename,
    WorkspaceRegularRenameReview,
    WorkspaceRegularRename,
    WorkspaceRegularMoveSelect,
    WorkspaceRegularMoveReview,
    WorkspaceRegularMove,
    WorkspaceRegularCopySelect,
    WorkspaceRegularCopyReview,
    WorkspaceRegularCopy,
    WorkspaceDirectoryRelocateSelect,
    WorkspaceDirectoryRelocateReview,
    WorkspaceDirectoryRelocate,
    WorkspaceDirectoryCopySelect,
    WorkspaceDirectoryCopyReview,
    WorkspaceDirectoryCopy,
    WorkspaceNativeTrashReview,
    WorkspaceNativeTrashMove,
    WorkspaceNativeTrashList,
    WorkspaceNativeTrashRestore,
    WorkspaceFileMove,
    WorkspaceFileTrash,
    WorkspaceTrashList,
    WorkspaceTrashRestore,
    WorkspaceFileDiff,
    WorkspaceGitStatus,
    WorkspaceGitScopeStatus,
    WorkspaceGitScopePatch,
    WorkspaceGitScopeStageReview,
    WorkspaceGitScopeStageApply,
    WorkspaceGitScopeGitlinkReview,
    WorkspaceGitScopeGitlinkApply,
    WorkspaceGitScopeCommitPreview,
    WorkspaceGitScopeCommitPatch,
    WorkspaceGitScopeCommitApply,
    WorkspaceGitScopeBranchReview,
    WorkspaceGitScopeBranchApply,
    WorkspaceGitScopeHistory,
    WorkspaceGitScopeRevisionFiles,
    WorkspaceGitScopeRevisionPatch,
    WorkspaceGitScopeFileHistory,
    WorkspaceGitScopeBlame,
    WorkspaceGitScopeRemoteStatus,
    WorkspaceGitScopeSyncReview,
    WorkspaceGitScopeSyncApply,
    WorkspaceGitScopeStashList,
    WorkspaceGitScopeStashPreview,
    WorkspaceGitScopeStashReview,
    WorkspaceGitScopeStashApply,
    WorkspaceGitScopeTagList,
    WorkspaceGitScopeTagReview,
    WorkspaceGitScopeTagApply,
    WorkspaceGitScopeRemoteTagList,
    WorkspaceGitScopeRemoteTagReview,
    WorkspaceGitScopeRemoteTagApply,
    WorkspaceGitScopeIntegrateTargets,
    WorkspaceGitScopeIntegrateReview,
    WorkspaceGitScopeIntegrateApply,
    WorkspaceGitScopeRecoveryState,
    WorkspaceGitScopeRecoveryReview,
    WorkspaceGitScopeRecoveryApply,
    WorkspaceGitStage,
    WorkspaceGitStageBatch,
    WorkspaceGitHostedReviews,
    WorkspaceGitHostedReviewBinding,
    WorkspaceGitHostedReviewContent,
    WorkspaceGitHostedReviewComment,
    WorkspaceGitHostedReviewTask,
    WorkspaceGitHostedReviewCommentPage,
    WorkspaceGitPartialStageReview,
    WorkspaceGitPartialStageApply,
    WorkspaceGitBranchList,
    WorkspaceGitBranchMutate,
    WorkspaceGitBranchWorkspace,
    WorkspaceGitBranchRemoteReview,
    WorkspaceGitRemoteCheckoutReview,
    WorkspaceGitBranchRemoteApply,
    WorkspaceGitCheckoutState,
    WorkspaceGitCheckoutApply,
    WorkspaceGitIntegrateState,
    WorkspaceGitIntegrate,
    WorkspaceGitStashList,
    WorkspaceGitStashPreview,
    WorkspaceGitDiscardReview,
    WorkspaceGitDiscard,
    WorkspaceGitIgnoreReview,
    WorkspaceGitIgnore,
    WorkspaceGitStashSave,
    WorkspaceGitStashApply,
    WorkspaceGitStashDrop,
    WorkspaceGitStashPop,
    WorkspaceGitCommitPreview,
    WorkspaceGitCommitPatch,
    WorkspaceGitCommitMessage,
    WorkspaceGitCommit,
    WorkspaceGitSyncState,
    WorkspaceGitSync,
    WorkspaceGitHistory,
    WorkspaceGitFileHistory,
    WorkspaceGitFileCompare,
    WorkspaceGitBlame,
    WorkspaceGitArchiveStart,
    WorkspaceGitArchiveRead,
    WorkspaceGitArchiveRelease,
    WorkspaceGitCompare,
    WorkspaceGitRetainedReviewDiff,
    WorkspaceGitOpenHostedReviewDiff,
    WorkspaceGitRevisionPatch,
    WorkspaceGitAiReviewPrepare,
    WorkspaceGitAiReviewGenerate,
    PromptAttachmentRead,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum MobileDeferredRoute {
    PromptImage(MobilePromptImageOperation),
    PromptFile(MobilePromptFileOperation),
    WorkspaceFile(MobileWorkspaceFileOperation),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct RequestRoutePolicy {
    pub(super) handler_family: RequestHandlerFamily,
    pub(super) mobile_allowed: bool,
    pub(super) runtime_mutation: RuntimeMutationPolicy,
    pub(super) post_response: PostResponseAction,
    pub(super) deferred_read: Option<DeferredReadRoute>,
    pub(super) deferred_write: Option<DeferredWriteRoute>,
    pub(super) coalesced_read: Option<CoalescedReadRoute>,
    pub(super) deferred_job: Option<DeferredJobRoute>,
    pub(super) mobile_deferred: Option<MobileDeferredRoute>,
    pub(super) conditional_deferred: Option<ConditionalDeferredRoute>,
}

pub(super) const LOCAL: RequestRoutePolicy = RequestRoutePolicy {
    handler_family: RequestHandlerFamily::Core,
    mobile_allowed: false,
    runtime_mutation: RuntimeMutationPolicy::Available,
    post_response: PostResponseAction::None,
    deferred_read: None,
    deferred_write: None,
    coalesced_read: None,
    deferred_job: None,
    mobile_deferred: None,
    conditional_deferred: None,
};

pub(super) const MOBILE: RequestRoutePolicy = RequestRoutePolicy {
    mobile_allowed: true,
    ..LOCAL
};

pub(super) const LOCAL_CONFLICT: RequestRoutePolicy = RequestRoutePolicy {
    runtime_mutation: RuntimeMutationPolicy::Conflicts,
    ..LOCAL
};

pub(super) const MOBILE_CONFLICT: RequestRoutePolicy = RequestRoutePolicy {
    mobile_allowed: true,
    ..LOCAL_CONFLICT
};

/// Cross-cutting system policy for one terminal-host request name.
///
/// Domain dispatch remains in the request modules. The rows are in
/// `request_table`, which keeps policy from drifting across authorization,
/// mutation admission, and post-response lifecycle handling.
pub(super) fn request_route_policy(request_type: &str) -> RequestRoutePolicy {
    let policy = match find_request(request_type) {
        Some(request) => request.policy,
        // Unknown to this version, so it is not assumed to be harmless.
        None if request_type.starts_with("codex.") => LOCAL_CONFLICT,
        None => LOCAL,
    };
    with_handler_family(policy, request_handler_family(request_type))
}

pub(super) fn request_handler_family(request_type: &str) -> RequestHandlerFamily {
    if request_type.starts_with("configuration.") {
        RequestHandlerFamily::Configuration
    } else if request_type.starts_with("automation.") {
        RequestHandlerFamily::Automation
    } else if request_type.starts_with("orchestration.") {
        RequestHandlerFamily::Orchestration
    } else {
        RequestHandlerFamily::Core
    }
}

const fn with_handler_family(
    policy: RequestRoutePolicy,
    handler_family: RequestHandlerFamily,
) -> RequestRoutePolicy {
    RequestRoutePolicy {
        handler_family,
        ..policy
    }
}

pub(super) fn early_deferred_route(request_type: &str) -> Option<EarlyDeferredRoute> {
    if request_type.starts_with("configuration.cloud.") {
        Some(EarlyDeferredRoute::ConfigurationCloud)
    } else if (request_type.starts_with("account.") && request_type != "account.status")
        || request_type.starts_with("mobile.cloud")
    {
        Some(EarlyDeferredRoute::AccountCloud)
    } else {
        None
    }
}

pub(super) const fn serialized_local(kind: SerializedRuntimeMutation) -> RequestRoutePolicy {
    RequestRoutePolicy {
        runtime_mutation: RuntimeMutationPolicy::Serialized(kind),
        ..LOCAL
    }
}

pub(super) const fn serialized_mobile(kind: SerializedRuntimeMutation) -> RequestRoutePolicy {
    RequestRoutePolicy {
        mobile_allowed: true,
        ..serialized_local(kind)
    }
}

pub(super) const fn mobile_deferred(route: DeferredReadRoute) -> RequestRoutePolicy {
    RequestRoutePolicy {
        mobile_allowed: true,
        deferred_read: Some(route),
        ..LOCAL
    }
}

pub(super) const fn local_deferred(route: DeferredReadRoute) -> RequestRoutePolicy {
    RequestRoutePolicy {
        deferred_read: Some(route),
        ..LOCAL
    }
}

pub(super) const fn mobile_conflicting_deferred_write(
    route: DeferredWriteRoute,
) -> RequestRoutePolicy {
    RequestRoutePolicy {
        mobile_allowed: true,
        runtime_mutation: RuntimeMutationPolicy::Conflicts,
        deferred_write: Some(route),
        ..LOCAL
    }
}

pub(super) const fn mobile_coalesced_read(route: CoalescedReadRoute) -> RequestRoutePolicy {
    RequestRoutePolicy {
        mobile_allowed: true,
        coalesced_read: Some(route),
        ..LOCAL
    }
}

pub(super) const fn mobile_deferred_job(route: DeferredJobRoute) -> RequestRoutePolicy {
    RequestRoutePolicy {
        mobile_allowed: true,
        deferred_job: Some(route),
        ..LOCAL
    }
}

pub(super) const fn local_deferred_job(route: DeferredJobRoute) -> RequestRoutePolicy {
    RequestRoutePolicy {
        deferred_job: Some(route),
        ..LOCAL
    }
}

pub(super) const fn mobile_conflicting_deferred_job(route: DeferredJobRoute) -> RequestRoutePolicy {
    RequestRoutePolicy {
        mobile_allowed: true,
        runtime_mutation: RuntimeMutationPolicy::Conflicts,
        deferred_job: Some(route),
        ..LOCAL
    }
}

pub(super) const fn local_conflicting_deferred_job(route: DeferredJobRoute) -> RequestRoutePolicy {
    RequestRoutePolicy {
        runtime_mutation: RuntimeMutationPolicy::Conflicts,
        deferred_job: Some(route),
        ..LOCAL
    }
}

pub(super) const fn conditional_deferred(route: ConditionalDeferredRoute) -> RequestRoutePolicy {
    RequestRoutePolicy {
        conditional_deferred: Some(route),
        ..LOCAL
    }
}

pub(super) const fn mobile_conditional_deferred(
    route: ConditionalDeferredRoute,
) -> RequestRoutePolicy {
    RequestRoutePolicy {
        mobile_allowed: true,
        ..conditional_deferred(route)
    }
}

pub(super) const fn mobile_deferred_operation(route: MobileDeferredRoute) -> RequestRoutePolicy {
    RequestRoutePolicy {
        mobile_allowed: true,
        mobile_deferred: Some(route),
        ..LOCAL
    }
}

pub(super) const fn mobile_conflicting_deferred_operation(
    route: MobileDeferredRoute,
) -> RequestRoutePolicy {
    RequestRoutePolicy {
        runtime_mutation: RuntimeMutationPolicy::Conflicts,
        ..mobile_deferred_operation(route)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combines_mobile_and_runtime_mutation_policy() {
        let create_managed = request_route_policy("workspace.createManaged");
        assert!(create_managed.mobile_allowed);
        assert_eq!(
            create_managed.runtime_mutation,
            RuntimeMutationPolicy::Conflicts
        );
        assert_eq!(
            request_route_policy("workspace.removeManaged").runtime_mutation,
            RuntimeMutationPolicy::Serialized(SerializedRuntimeMutation::RemoveManagedWorkspace)
        );
        assert_eq!(request_route_policy("workspace.upsert"), LOCAL_CONFLICT);
        assert_eq!(
            request_route_policy("workspace.remove").runtime_mutation,
            RuntimeMutationPolicy::Serialized(SerializedRuntimeMutation::RemoveWorkspace)
        );
        assert_eq!(request_route_policy("workspace.list"), MOBILE);
        assert_eq!(request_route_policy("unknown.request"), LOCAL);
        for request in [
            "mobile.workspaceFile.write",
            "mobile.workspaceFile.create",
            "mobile.workspaceDirectory.create",
            "mobile.workspaceFile.rename",
            "mobile.workspaceFile.move",
            "mobile.workspaceFile.trash",
            "mobile.workspaceTrash.restore",
            "mobile.workspaceGit.stage",
        ] {
            let policy = request_route_policy(request);
            assert!(policy.mobile_allowed, "{request}");
            assert_eq!(
                policy.runtime_mutation,
                RuntimeMutationPolicy::Conflicts,
                "{request}"
            );
            assert!(policy.mobile_deferred.is_some(), "{request}");
        }
    }

    #[test]
    fn codex_routes_default_to_conflicting_except_declared_non_writers() {
        assert_eq!(
            request_route_policy("codex.turn.start").runtime_mutation,
            RuntimeMutationPolicy::Conflicts
        );
        for request in [
            "codex.thread.list",
            "codex.thread.history",
            "codex.thread.snapshot",
            "codex.model.list",
            "codex.turn.interrupt",
        ] {
            assert_eq!(
                request_route_policy(request).runtime_mutation,
                RuntimeMutationPolicy::Available,
                "{request}"
            );
        }
    }

    #[test]
    fn host_lifecycle_actions_are_declared_as_route_policy() {
        let restart = request_route_policy("host.restart");
        assert!(restart.mobile_allowed);
        assert_eq!(restart.post_response, PostResponseAction::Restart);

        let shutdown = request_route_policy("host.shutdown");
        assert!(!shutdown.mobile_allowed);
        assert_eq!(shutdown.post_response, PostResponseAction::Shutdown);
    }

    #[test]
    fn deferred_read_routes_are_typed_and_mobile_safe() {
        let expected = [
            (
                "projectConfig.effective",
                DeferredReadRoute::ProjectConfigEffective,
            ),
            (
                "project.branches.list",
                DeferredReadRoute::ProjectBranchesList,
            ),
            (
                "workspace.repositoryWebUrl",
                DeferredReadRoute::WorkspaceRepositoryWebUrl,
            ),
            ("hostDirectory.list", DeferredReadRoute::HostDirectoryList),
        ];

        for (request_type, route) in expected {
            let policy = request_route_policy(request_type);
            assert!(policy.mobile_allowed, "{request_type}");
            assert_eq!(policy.deferred_read, Some(route), "{request_type}");
        }
    }

    #[test]
    fn project_registration_is_a_typed_deferred_write() {
        let policy = request_route_policy("project.register");
        assert!(policy.mobile_allowed);
        assert_eq!(policy.runtime_mutation, RuntimeMutationPolicy::Conflicts);
        assert_eq!(
            policy.deferred_write,
            Some(DeferredWriteRoute::ProjectRegister)
        );
    }

    #[test]
    fn shared_scratch_mutations_conflict_with_runtime_mutations() {
        for request_type in [
            "tab.scratch.ensure",
            "tab.scratch.remove",
            "tab.scratch.rename",
            "tab.scratch.write",
        ] {
            let policy = request_route_policy(request_type);
            assert!(!policy.mobile_allowed, "{request_type}");
            assert_eq!(
                policy.runtime_mutation,
                RuntimeMutationPolicy::Conflicts,
                "{request_type}"
            );
        }
    }

    #[test]
    fn workspace_sidebar_snapshot_is_a_typed_coalesced_read() {
        let policy = request_route_policy("workspaceSidebar.snapshot");
        assert!(policy.mobile_allowed);
        assert_eq!(
            policy.coalesced_read,
            Some(CoalescedReadRoute::WorkspaceSidebarSnapshot)
        );
    }

    #[test]
    fn prompt_image_routes_are_typed_mobile_deferred_operations() {
        let expected = [
            (
                "mobile.promptImage.start",
                MobilePromptImageOperation::Start,
            ),
            (
                "mobile.promptImage.chunk",
                MobilePromptImageOperation::Chunk,
            ),
            (
                "mobile.promptImage.complete",
                MobilePromptImageOperation::Complete,
            ),
            (
                "mobile.promptImage.cancel",
                MobilePromptImageOperation::Cancel,
            ),
        ];
        for (request_type, operation) in expected {
            let policy = request_route_policy(request_type);
            assert!(policy.mobile_allowed, "{request_type}");
            assert_eq!(
                policy.mobile_deferred,
                Some(MobileDeferredRoute::PromptImage(operation)),
                "{request_type}"
            );
        }
    }

    #[test]
    fn prompt_file_routes_are_typed_mobile_deferred_operations() {
        let expected = [
            ("mobile.promptFile.start", MobilePromptFileOperation::Start),
            ("mobile.promptFile.chunk", MobilePromptFileOperation::Chunk),
            (
                "mobile.promptFile.complete",
                MobilePromptFileOperation::Complete,
            ),
            (
                "mobile.promptFile.cancel",
                MobilePromptFileOperation::Cancel,
            ),
        ];
        for (request_type, operation) in expected {
            let policy = request_route_policy(request_type);
            assert!(policy.mobile_allowed, "{request_type}");
            assert_eq!(
                policy.mobile_deferred,
                Some(MobileDeferredRoute::PromptFile(operation)),
                "{request_type}"
            );
        }
    }

    #[test]
    fn workspace_file_routes_are_typed_mobile_deferred_operations() {
        let expected = [
            (
                "mobile.workspaceQuickOpen.start",
                MobileWorkspaceFileOperation::QuickOpenStart,
            ),
            (
                "mobile.workspaceQuickOpen.search",
                MobileWorkspaceFileOperation::QuickOpenSearch,
            ),
            (
                "mobile.workspaceContent.search",
                MobileWorkspaceFileOperation::WorkspaceContentSearch,
            ),
            (
                "mobile.workspaceContent.start",
                MobileWorkspaceFileOperation::WorkspaceContentStart,
            ),
            (
                "mobile.workspaceContent.next",
                MobileWorkspaceFileOperation::WorkspaceContentNext,
            ),
            (
                "mobile.workspaceFilename.start",
                MobileWorkspaceFileOperation::WorkspaceFilenameStart,
            ),
            (
                "mobile.workspaceFilename.next",
                MobileWorkspaceFileOperation::WorkspaceFilenameNext,
            ),
            (
                "mobile.workspaceWatch.start",
                MobileWorkspaceFileOperation::WorkspaceWatchStart,
            ),
            (
                "mobile.workspaceFile.read",
                MobileWorkspaceFileOperation::WorkspaceFileRead,
            ),
            (
                "mobile.workspaceLanguage.status",
                MobileWorkspaceFileOperation::WorkspaceLanguageStatus,
            ),
            (
                "mobile.workspaceLanguage.navigate",
                MobileWorkspaceFileOperation::WorkspaceLanguageNavigate,
            ),
            (
                "mobile.workspaceEntry.details",
                MobileWorkspaceFileOperation::WorkspaceEntryDetails,
            ),
            (
                "mobile.workspaceFile.imagePreview",
                MobileWorkspaceFileOperation::WorkspaceImagePreview,
            ),
            (
                "mobile.workspaceFile.mediaPreview",
                MobileWorkspaceFileOperation::WorkspaceMediaPreview,
            ),
            (
                "mobile.promptAttachment.read",
                MobileWorkspaceFileOperation::PromptAttachmentRead,
            ),
        ];
        for (request_type, operation) in expected {
            let policy = request_route_policy(request_type);
            assert!(policy.mobile_allowed, "{request_type}");
            assert_eq!(
                policy.mobile_deferred,
                Some(MobileDeferredRoute::WorkspaceFile(operation)),
                "{request_type}"
            );
        }
    }

    #[test]
    fn cli_registration_routes_are_typed_deferred_jobs() {
        let expected = [
            ("cliRegistration.status", CliRegistrationOperation::Status),
            ("cliRegistration.install", CliRegistrationOperation::Install),
        ];
        for (request_type, operation) in expected {
            let policy = request_route_policy(request_type);
            assert!(policy.mobile_allowed, "{request_type}");
            assert_eq!(
                policy.deferred_job,
                Some(DeferredJobRoute::CliRegistration(operation)),
                "{request_type}"
            );
            assert_eq!(operation.request_type(), request_type);
        }
    }

    #[test]
    fn agent_quota_routes_are_typed_deferred_jobs() {
        let expected = [
            ("agentQuota.snapshot", AgentQuotaOperation::QuotaSnapshot),
            ("agentUsage.snapshot", AgentQuotaOperation::UsageSnapshot),
            (
                "agentQuota.fetchClaudeTui",
                AgentQuotaOperation::FetchClaudeTui,
            ),
            (
                "agentQuota.consumeCodexResetCredit",
                AgentQuotaOperation::ConsumeCodexResetCredit,
            ),
        ];
        for (request_type, operation) in expected {
            let policy = request_route_policy(request_type);
            assert!(policy.mobile_allowed, "{request_type}");
            assert_eq!(
                policy.deferred_job,
                Some(DeferredJobRoute::AgentQuota(operation)),
                "{request_type}"
            );
        }
    }

    #[test]
    fn native_usage_profiles_is_not_a_mobile_route() {
        let policy = request_route_policy("agentUsage.nativeProfiles");
        assert!(!policy.mobile_allowed);
        assert_eq!(
            policy.deferred_job,
            Some(DeferredJobRoute::AgentQuota(
                AgentQuotaOperation::NativeUsageProfiles
            ))
        );
    }

    #[test]
    fn ai_text_routes_are_typed_deferred_jobs() {
        let expected = [
            ("aiText.agentTitle.generate", AiTextOperation::AgentTitle),
            (
                "aiText.workspaceIdentity.generate",
                AiTextOperation::WorkspaceIdentity,
            ),
            (
                "aiText.speechMessage.generate",
                AiTextOperation::SpeechMessage,
            ),
        ];
        for (request_type, operation) in expected {
            let policy = request_route_policy(request_type);
            assert!(policy.mobile_allowed, "{request_type}");
            assert_eq!(
                policy.deferred_job,
                Some(DeferredJobRoute::AiText(operation)),
                "{request_type}"
            );
        }
    }

    #[test]
    fn ai_dictation_routes_are_typed_deferred_jobs() {
        let local = request_route_policy("aiDictation.transcribe");
        assert!(!local.mobile_allowed);
        assert_eq!(
            local.deferred_job,
            Some(DeferredJobRoute::AiDictation(
                AiDictationOperation::LocalTranscribe
            ))
        );

        let mobile = request_route_policy("mobile.aiDictation.transcribe");
        assert!(mobile.mobile_allowed);
        assert_eq!(
            mobile.deferred_job,
            Some(DeferredJobRoute::AiDictation(
                AiDictationOperation::MobileTranscribe
            ))
        );
    }

    #[test]
    fn workspace_deferred_routes_preserve_distinct_policy() {
        let create = request_route_policy("workspace.createManaged");
        assert!(create.mobile_allowed);
        assert_eq!(create.runtime_mutation, RuntimeMutationPolicy::Conflicts);
        assert_eq!(
            create.deferred_job,
            Some(DeferredJobRoute::Workspace(
                WorkspaceDeferredOperation::CreateManaged
            ))
        );

        let setup = request_route_policy("workspace.runSetup");
        assert!(!setup.mobile_allowed);
        assert_eq!(setup.runtime_mutation, RuntimeMutationPolicy::Conflicts);
        assert_eq!(
            setup.deferred_job,
            Some(DeferredJobRoute::Workspace(
                WorkspaceDeferredOperation::RunSetup
            ))
        );

        let impact = request_route_policy("workspace.storageImpact");
        assert!(impact.mobile_allowed);
        assert_eq!(impact.runtime_mutation, RuntimeMutationPolicy::Available);
        assert_eq!(
            impact.deferred_job,
            Some(DeferredJobRoute::Workspace(
                WorkspaceDeferredOperation::StorageImpact
            ))
        );
    }

    #[test]
    fn terminal_and_agent_skill_routes_are_typed_deferred_jobs() {
        let write = request_route_policy("write");
        assert!(write.mobile_allowed);
        assert_eq!(write.runtime_mutation, RuntimeMutationPolicy::Conflicts);
        assert_eq!(
            write.deferred_job,
            Some(DeferredJobRoute::Terminal(TerminalDeferredOperation::Write))
        );

        let verified = request_route_policy("agent.writeVerified");
        assert!(!verified.mobile_allowed);
        assert_eq!(verified.runtime_mutation, RuntimeMutationPolicy::Conflicts);
        assert_eq!(
            verified.deferred_job,
            Some(DeferredJobRoute::Terminal(
                TerminalDeferredOperation::WriteVerified
            ))
        );

        let interrupt = request_route_policy("agent.interruptVerified");
        assert!(!interrupt.mobile_allowed);
        assert_eq!(interrupt.runtime_mutation, RuntimeMutationPolicy::Conflicts);
        assert_eq!(
            interrupt.deferred_job,
            Some(DeferredJobRoute::Terminal(
                TerminalDeferredOperation::InterruptVerified
            ))
        );
        let mobile = request_route_policy("mobile.agent.interruptVerified");
        assert!(mobile.mobile_allowed);
        assert_eq!(mobile.runtime_mutation, RuntimeMutationPolicy::Conflicts);
        assert_eq!(
            mobile.deferred_job,
            Some(DeferredJobRoute::Terminal(
                TerminalDeferredOperation::MobileInterruptVerified
            ))
        );
        let steer = request_route_policy("mobile.agent.steerVerified");
        assert!(steer.mobile_allowed);
        assert_eq!(steer.runtime_mutation, RuntimeMutationPolicy::Conflicts);
        assert_eq!(
            steer.deferred_job,
            Some(DeferredJobRoute::Terminal(
                TerminalDeferredOperation::MobileSteerVerified
            ))
        );
        let pin = request_route_policy("mobile.tab.pin.cas");
        assert!(pin.mobile_allowed);
        assert_eq!(pin.runtime_mutation, RuntimeMutationPolicy::Conflicts);

        let terminate = request_route_policy("agent.terminateVerified");
        assert!(!terminate.mobile_allowed);
        assert_eq!(terminate.runtime_mutation, RuntimeMutationPolicy::Conflicts);
        assert!(terminate.deferred_job.is_none());

        let pulse = request_route_policy("terminal.pulse.configure");
        assert!(!pulse.mobile_allowed);
        assert_eq!(pulse.runtime_mutation, RuntimeMutationPolicy::Conflicts);
        assert_eq!(
            pulse.deferred_job,
            Some(DeferredJobRoute::Terminal(
                TerminalDeferredOperation::PulseConfigure
            ))
        );

        let install = request_route_policy("agentSkill.install");
        assert!(install.mobile_allowed);
        assert_eq!(install.runtime_mutation, RuntimeMutationPolicy::Available);
        assert_eq!(
            install.deferred_job,
            Some(DeferredJobRoute::AgentSkill(AgentSkillOperation::Install))
        );
    }

    #[test]
    fn payload_dependent_routes_keep_typed_identity_and_mobile_policy() {
        let local_settings = request_route_policy("runtimeSettings.update");
        assert!(!local_settings.mobile_allowed);
        assert_eq!(
            local_settings.conditional_deferred,
            Some(ConditionalDeferredRoute::RuntimeSettingsUpdate(
                RuntimeSettingsUpdateSurface::Local
            ))
        );

        let mobile_settings = request_route_policy("mobile.runtimeSettings.update");
        assert!(mobile_settings.mobile_allowed);
        assert_eq!(
            mobile_settings.conditional_deferred,
            Some(ConditionalDeferredRoute::RuntimeSettingsUpdate(
                RuntimeSettingsUpdateSurface::Mobile
            ))
        );

        let automation = request_route_policy("automation.policy");
        assert!(automation.mobile_allowed);
        assert_eq!(
            automation.conditional_deferred,
            Some(ConditionalDeferredRoute::AutomationPolicyShow)
        );

        let status = request_route_policy("mobile.status.get");
        assert!(status.mobile_allowed);
        assert_eq!(
            status.conditional_deferred,
            Some(ConditionalDeferredRoute::MobileNetworkSnapshot)
        );
    }

    #[test]
    fn handler_family_is_resolved_once_by_the_route_registry() {
        assert_eq!(
            request_handler_family("configuration.snapshot"),
            RequestHandlerFamily::Configuration
        );
        assert_eq!(
            request_handler_family("automation.list"),
            RequestHandlerFamily::Automation
        );
        assert_eq!(
            request_handler_family("orchestration.status"),
            RequestHandlerFamily::Orchestration
        );
        assert_eq!(
            request_handler_family("workspace.list"),
            RequestHandlerFamily::Core
        );
    }

    #[test]
    fn cloud_and_account_early_routes_are_classified_once() {
        assert_eq!(
            early_deferred_route("configuration.cloud.head"),
            Some(EarlyDeferredRoute::ConfigurationCloud)
        );
        assert_eq!(
            early_deferred_route("account.signOut"),
            Some(EarlyDeferredRoute::AccountCloud)
        );
        assert_eq!(
            early_deferred_route("mobile.cloudEnrollment.create"),
            Some(EarlyDeferredRoute::AccountCloud)
        );
        assert_eq!(early_deferred_route("account.status"), None);
        assert_eq!(early_deferred_route("workspace.list"), None);
    }

    #[test]
    fn read_only_store_queries_are_deferred_with_preserved_mobile_access() {
        let local_cases = [
            ("desktopSettings.get", DeferredReadRoute::DesktopSettingsGet),
            ("runtimeSettings.get", DeferredReadRoute::RuntimeSettingsGet),
            ("gitFavorites.get", DeferredReadRoute::GitFavoritesGet),
            (
                "gitFavorites.forWorkspace",
                DeferredReadRoute::GitFavoritesForWorkspace,
            ),
            (
                "gitFavorites.forDirectory",
                DeferredReadRoute::GitFavoritesForDirectory,
            ),
            ("tab.pin.list", DeferredReadRoute::TabPinList),
        ];
        for (request_type, expected) in local_cases {
            let policy = request_route_policy(request_type);
            assert!(!policy.mobile_allowed, "{request_type}");
            assert_eq!(policy.deferred_read, Some(expected), "{request_type}");
        }

        let mobile_cases = [
            ("project.list", DeferredReadRoute::ProjectList),
            ("workspace.listAll", DeferredReadRoute::WorkspaceListAll),
            (
                "workspaceSection.list",
                DeferredReadRoute::WorkspaceSectionList,
            ),
            ("workspaceTag.list", DeferredReadRoute::WorkspaceTagList),
        ];
        for (request_type, expected) in mobile_cases {
            let policy = request_route_policy(request_type);
            assert!(policy.mobile_allowed, "{request_type}");
            assert_eq!(policy.deferred_read, Some(expected), "{request_type}");
        }
    }
}
