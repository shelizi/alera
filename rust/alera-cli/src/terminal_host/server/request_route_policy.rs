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

const LOCAL: RequestRoutePolicy = RequestRoutePolicy {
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

const MOBILE: RequestRoutePolicy = RequestRoutePolicy {
    mobile_allowed: true,
    ..LOCAL
};

const LOCAL_CONFLICT: RequestRoutePolicy = RequestRoutePolicy {
    runtime_mutation: RuntimeMutationPolicy::Conflicts,
    ..LOCAL
};

const MOBILE_CONFLICT: RequestRoutePolicy = RequestRoutePolicy {
    mobile_allowed: true,
    ..LOCAL_CONFLICT
};

/// Cross-cutting system policy for one terminal-host request name.
///
/// Domain dispatch remains in the request modules. This registry owns only
/// policy that otherwise drifts across authorization, mutation admission, and
/// post-response lifecycle handling.
pub(super) fn request_route_policy(request_type: &str) -> RequestRoutePolicy {
    if request_type.starts_with("codex.") {
        let runtime_mutation = if matches!(
            request_type,
            "codex.thread.list"
                | "codex.threads.list"
                | "codex.session.list"
                | "codex.thread.history"
                | "codex.thread.turns.list"
                | "codex.session.history"
                | "codex.thread.snapshot"
                | "codex.thread.items.list"
                | "codex.model.list"
                | "codex.collaborationModes.list"
                | "codex.skills.list"
                | "codex.apps.list"
                | "codex.turn.interrupt"
        ) {
            RuntimeMutationPolicy::Available
        } else {
            RuntimeMutationPolicy::Conflicts
        };
        return with_handler_family(
            RequestRoutePolicy {
                runtime_mutation,
                ..LOCAL
            },
            request_handler_family(request_type),
        );
    }

    let policy = match request_type {
        "mobile.management.access"
        | "mobile.management.attention"
        | "mobile.management.bots"
        | "mobile.management.rooms"
        | "mobile.management.roomNotices"
        | "mobile.management.roomMessages"
        | "mobile.management.roomRelations"
        | "mobile.management.roomBoard"
        | "mobile.management.roomAgents"
        | "mobile.management.roomCommands"
        | "mobile.management.roomChangeDiff"
        | "mobile.management.roomReview"
        | "mobile.management.searchRoomMessages"
        | "mobile.management.setRoomSearchFuzzy"
        | "mobile.management.markRoomRead"
        | "mobile.management.setRoomLiveReplies"
        | "mobile.management.setRoomUndo"
        | "mobile.management.setBotWakesADay"
        | "mobile.management.setRoomReminder"
        | "mobile.management.setBotWorkerLimit"
        | "mobile.management.setBotDispatchOrder"
        | "mobile.management.setBotReportFormat"
        | "mobile.management.setRoomKeepWarm"
        | "mobile.management.leadTodos"
        | "mobile.management.sessions"
        | "mobile.management.sessionStatus"
        | "mobile.management.sessionHistory"
        | "mobile.management.actionReceipts"
        | "mobile.management.toolDetail"
        | "mobile.management.attachmentContent"
        | "mobile.management.events" => MOBILE,
        "mobile.management.createSession"
        | "mobile.management.updateSession"
        | "mobile.management.saveBots"
        | "mobile.management.postRoomMessage"
        | "mobile.management.answerRoomQuestion"
        | "mobile.management.resolveBotCreationQuestion"
        | "mobile.management.dismissRoomQuestion"
        | "mobile.management.pinRoomMessage"
        | "mobile.management.acceptAssignment"
        | "mobile.management.followRoomAgent"
        | "mobile.management.unfollowRoomAgent"
        | "mobile.management.askLeadToCheck"
        | "mobile.management.stopAssignment"
        | "mobile.management.cancelRoomMessage"
        | "mobile.management.recallRoomMessage"
        | "mobile.management.startRoomWorker"
        | "mobile.management.sendRoomMessageNow"
        | "mobile.management.retryRoomMessage"
        | "mobile.management.setRoomLead"
        | "mobile.management.ensureRoomLead"
        | "mobile.management.saveRoomLead"
        | "mobile.management.roomLeadOptions"
        | "mobile.management.roomAgentModels"
        | "mobile.management.setRoomLeadOption"
        | "mobile.management.createBotSession"
        | "mobile.management.switchAgent"
        | "mobile.management.rewindSession"
        | "mobile.management.forkBotSession"
        | "mobile.management.uploadAttachment"
        | "mobile.management.saveBotSchedule"
        | "mobile.management.deleteBotSchedule"
        | "mobile.management.runBotSchedule"
        | "mobile.management.saveLeadTodo"
        | "mobile.management.deleteLeadTodo"
        | "mobile.management.startSession"
        | "mobile.management.prompt"
        | "mobile.management.setConfigOption"
        | "mobile.management.actionDecision" => MOBILE_CONFLICT,
        "mobile.management.cancel"
        | "mobile.management.stopRoomAnswer"
        | "mobile.management.stop"
        | "mobile.management.permission"
        | "mobile.management.flushHistory" => MOBILE,
        "host.restart" => RequestRoutePolicy {
            mobile_allowed: true,
            post_response: PostResponseAction::Restart,
            ..LOCAL
        },
        "host.shutdown" => RequestRoutePolicy {
            post_response: PostResponseAction::Shutdown,
            ..LOCAL
        },

        "terminal.ensureInitial" | "terminal.createDesktopShell" => LOCAL_CONFLICT,
        "languageNavigation.local.snapshot" | "languageNavigation.local.review" => LOCAL,
        "languageNavigation.local.apply" => LOCAL_CONFLICT,

        "automation.approve"
        | "automation.import"
        | "automation.restore"
        | "automation.resume"
        | "automation.runNow"
        | "automation.upsert"
        | "project.rename"
        | "projectConfig.remove"
        | "projectConfig.upsert"
        | "tab.rename"
        | "tab.useAutomaticTitle"
        | "terminal.attach"
        | "terminal.create"
        | "terminal.restart"
        | "terminate"
        | "workbenchViewPrefs.update"
        | "workspace.rename"
        | "workspace.setPinned"
        | "workspace.setArchived"
        | "workspaceRelation.link"
        | "workspaceRelation.unlink"
        | "workspaceSection.create"
        | "workspaceSection.remove"
        | "workspaceSection.setForWorkspace"
        | "workspaceTag.create"
        | "workspaceTag.remove"
        | "workspaceTag.setForWorkspace"
        | "mobile.gitFavorites.compareAndSet"
        | "mobile.tab.pin.cas"
        | "mobile.agentContext.summarize"
        | "mobile.terminalModel.switch"
        | "mobile.terminalModel.cancel"
        | "mobile.agentHistory.resume" => MOBILE_CONFLICT,
        "mobile.agentContext.get"
        | "mobile.terminalModel.get"
        | "mobile.agentHistory.access"
        | "mobile.agentHistory.search"
        | "mobile.agentHistory.preview"
        | "mobile.agentHistory.locate" => MOBILE,
        "mobile.desktopNavigation.windows"
        | "mobile.desktopNavigation.status"
        | "terminal.historyPage" => MOBILE,
        "mobile.desktopNavigation.request" => MOBILE_CONFLICT,

        // Desktop-local routes remain local; authenticated mobile uses its
        // dedicated, redacted history projection.
        "agentHistory.search" => local_deferred(DeferredReadRoute::AgentHistorySearch),
        "agentHistory.clear" => local_deferred(DeferredReadRoute::AgentHistoryClear),
        "desktopSettings.get" => local_deferred(DeferredReadRoute::DesktopSettingsGet),
        "runtimeSettings.get" => local_deferred(DeferredReadRoute::RuntimeSettingsGet),
        "gitFavorites.get" => local_deferred(DeferredReadRoute::GitFavoritesGet),
        "gitFavorites.forWorkspace" => local_deferred(DeferredReadRoute::GitFavoritesForWorkspace),
        "gitFavorites.forDirectory" => local_deferred(DeferredReadRoute::GitFavoritesForDirectory),
        "tab.pin.list" => local_deferred(DeferredReadRoute::TabPinList),
        "project.list" => mobile_deferred(DeferredReadRoute::ProjectList),
        "workspace.listAll" => mobile_deferred(DeferredReadRoute::WorkspaceListAll),
        "workspaceSection.list" => mobile_deferred(DeferredReadRoute::WorkspaceSectionList),
        "workspaceTag.list" => mobile_deferred(DeferredReadRoute::WorkspaceTagList),
        "agentHistory.locateExact" => LOCAL,
        "agentHistory.messages"
        | "agentContext.get"
        | "agentContext.summarize"
        | "terminalModel.get"
        | "terminalModel.switch"
        | "terminalModel.cancel" => LOCAL,
        "agentHistory.resumeExact" => LOCAL_CONFLICT,

        "project.register" => {
            mobile_conflicting_deferred_write(DeferredWriteRoute::ProjectRegister)
        }

        "workspaceSidebar.snapshot" => {
            mobile_coalesced_read(CoalescedReadRoute::WorkspaceSidebarSnapshot)
        }

        "mobile.promptImage.start" => mobile_deferred_operation(MobileDeferredRoute::PromptImage(
            MobilePromptImageOperation::Start,
        )),
        "mobile.promptImage.chunk" => mobile_deferred_operation(MobileDeferredRoute::PromptImage(
            MobilePromptImageOperation::Chunk,
        )),
        "mobile.promptImage.complete" => mobile_deferred_operation(
            MobileDeferredRoute::PromptImage(MobilePromptImageOperation::Complete),
        ),
        "mobile.promptImage.cancel" => mobile_deferred_operation(MobileDeferredRoute::PromptImage(
            MobilePromptImageOperation::Cancel,
        )),
        "mobile.promptFile.start" => mobile_deferred_operation(MobileDeferredRoute::PromptFile(
            MobilePromptFileOperation::Start,
        )),
        "mobile.promptFile.chunk" => mobile_deferred_operation(MobileDeferredRoute::PromptFile(
            MobilePromptFileOperation::Chunk,
        )),
        "mobile.promptFile.complete" => mobile_deferred_operation(MobileDeferredRoute::PromptFile(
            MobilePromptFileOperation::Complete,
        )),
        "mobile.promptFile.cancel" => mobile_deferred_operation(MobileDeferredRoute::PromptFile(
            MobilePromptFileOperation::Cancel,
        )),
        "mobile.workspaceQuickOpen.start" => mobile_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::QuickOpenStart),
        ),
        "mobile.workspaceQuickOpen.search" => mobile_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::QuickOpenSearch),
        ),
        "mobile.workspaceContent.search" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceContentSearch,
            ))
        }
        "mobile.workspaceContent.start" => mobile_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceContentStart),
        ),
        "mobile.workspaceContent.next" => mobile_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceContentNext),
        ),
        "mobile.workspaceFilename.start" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceFilenameStart,
            ))
        }
        "mobile.workspaceFilename.next" => mobile_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceFilenameNext),
        ),
        "mobile.workspaceWatch.start" => mobile_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceWatchStart),
        ),
        "mobile.workspaceFile.imagePreview" => mobile_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceImagePreview),
        ),
        "mobile.workspaceFile.mediaPreview" => mobile_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceMediaPreview),
        ),
        "mobile.workspaceFile.read" => mobile_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceFileRead),
        ),
        "mobile.workspaceLanguage.status" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceLanguageStatus,
            ))
        }
        "mobile.workspaceLanguage.navigate" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceLanguageNavigate,
            ))
        }
        "mobile.workspaceEntry.details" => mobile_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceEntryDetails),
        ),
        "mobile.workspaceDirectory.list" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceDirectoryList,
            ))
        }
        "mobile.workspaceFile.write" => mobile_conflicting_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceFileWrite),
        ),
        "mobile.workspaceDirectory.create" => {
            mobile_conflicting_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceDirectoryCreate,
            ))
        }
        "mobile.workspaceFile.create" => mobile_conflicting_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceFileCreate),
        ),
        "mobile.workspaceUpload.review" => mobile_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceUploadReview),
        ),
        "mobile.workspaceUpload.start" => mobile_conflicting_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceUploadStart),
        ),
        "mobile.workspaceUpload.chunk" => mobile_conflicting_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceUploadChunk),
        ),
        "mobile.workspaceUpload.complete" => {
            mobile_conflicting_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceUploadComplete,
            ))
        }
        "mobile.workspaceUpload.cancel" => mobile_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceUploadCancel),
        ),
        "mobile.workspaceZip.inspect" => mobile_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceZipInspect),
        ),
        "mobile.workspaceZip.review" => mobile_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceZipReview),
        ),
        "mobile.workspaceZip.extract" => mobile_conflicting_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceZipExtract),
        ),
        "mobile.workspaceZip.createReview" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceZipCreateReview,
            ))
        }
        "mobile.workspaceZip.create" => mobile_conflicting_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceZipCreate),
        ),
        "mobile.workspaceRecovery.review" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceNativeTrashReview,
            ))
        }
        "mobile.workspaceRecovery.trash" => {
            mobile_conflicting_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceNativeTrashMove,
            ))
        }
        "mobile.workspaceRecovery.list" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceNativeTrashList,
            ))
        }
        "mobile.workspaceRecovery.restore" => {
            mobile_conflicting_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceNativeTrashRestore,
            ))
        }
        "mobile.workspaceDirectory.copySelect" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceDirectoryCopySelect,
            ))
        }
        "mobile.workspaceDirectory.copyReview" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceDirectoryCopyReview,
            ))
        }
        "mobile.workspaceDirectory.copy" => {
            mobile_conflicting_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceDirectoryCopy,
            ))
        }
        "mobile.workspaceDirectory.relocateSelect" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceDirectoryRelocateSelect,
            ))
        }
        "mobile.workspaceDirectory.relocateReview" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceDirectoryRelocateReview,
            ))
        }
        "mobile.workspaceDirectory.relocate" => {
            mobile_conflicting_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceDirectoryRelocate,
            ))
        }
        "mobile.workspaceFile.copySelect" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceRegularCopySelect,
            ))
        }
        "mobile.workspaceFile.copyReview" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceRegularCopyReview,
            ))
        }
        "mobile.workspaceFile.copyRegular" => mobile_conflicting_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceRegularCopy),
        ),
        "mobile.workspaceFile.moveSelect" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceRegularMoveSelect,
            ))
        }
        "mobile.workspaceFile.moveReview" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceRegularMoveReview,
            ))
        }
        "mobile.workspaceFile.moveRegular" => mobile_conflicting_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceRegularMove),
        ),
        "mobile.workspaceFile.renameReview" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceRegularRenameReview,
            ))
        }
        "mobile.workspaceFile.renameRegular" => {
            mobile_conflicting_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceRegularRename,
            ))
        }
        "mobile.workspaceFile.rename" => mobile_conflicting_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceFileRename),
        ),
        "mobile.workspaceFile.move" => mobile_conflicting_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceFileMove),
        ),
        "mobile.workspaceFile.trash" => mobile_conflicting_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceFileTrash),
        ),
        "mobile.workspaceTrash.list" => mobile_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceTrashList),
        ),
        "mobile.workspaceTrash.restore" => mobile_conflicting_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceTrashRestore),
        ),
        "mobile.workspaceFile.diff" => mobile_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceFileDiff),
        ),
        "mobile.workspaceGit.status" => mobile_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceGitStatus),
        ),
        "mobile.workspaceGit.scopeStatus" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeStatus,
            ))
        }
        "mobile.workspaceGit.scopePatch" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopePatch,
            ))
        }
        "mobile.workspaceGit.scopeStageReview" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeStageReview,
            ))
        }
        "mobile.workspaceGit.scopeStageApply" => {
            mobile_conflicting_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeStageApply,
            ))
        }
        "mobile.workspaceGit.scopeGitlinkReview" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeGitlinkReview,
            ))
        }
        "mobile.workspaceGit.scopeGitlinkApply" => {
            mobile_conflicting_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeGitlinkApply,
            ))
        }
        "mobile.workspaceGit.scopeCommitPreview" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeCommitPreview,
            ))
        }
        "mobile.workspaceGit.scopeCommitPatch" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeCommitPatch,
            ))
        }
        "mobile.workspaceGit.scopeCommitApply" => {
            mobile_conflicting_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeCommitApply,
            ))
        }
        "mobile.workspaceGit.scopeBranchReview" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeBranchReview,
            ))
        }
        "mobile.workspaceGit.scopeBranchApply" => {
            mobile_conflicting_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeBranchApply,
            ))
        }
        "mobile.workspaceGit.scopeHistory" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeHistory,
            ))
        }
        "mobile.workspaceGit.scopeRevisionFiles" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeRevisionFiles,
            ))
        }
        "mobile.workspaceGit.scopeRevisionPatch" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeRevisionPatch,
            ))
        }
        "mobile.workspaceGit.scopeFileHistory" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeFileHistory,
            ))
        }
        "mobile.workspaceGit.scopeBlame" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeBlame,
            ))
        }
        "mobile.workspaceGit.scopeRemoteStatus" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeRemoteStatus,
            ))
        }
        "mobile.workspaceGit.scopeTagList" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeTagList,
            ))
        }
        "mobile.workspaceGit.scopeTagReview" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeTagReview,
            ))
        }
        "mobile.workspaceGit.scopeTagApply" => {
            mobile_conflicting_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeTagApply,
            ))
        }
        "mobile.workspaceGit.scopeRemoteTagList" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeRemoteTagList,
            ))
        }
        "mobile.workspaceGit.scopeRemoteTagReview" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeRemoteTagReview,
            ))
        }
        "mobile.workspaceGit.scopeRemoteTagApply" => {
            mobile_conflicting_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeRemoteTagApply,
            ))
        }
        "mobile.workspaceGit.scopeIntegrateTargets" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeIntegrateTargets,
            ))
        }
        "mobile.workspaceGit.scopeIntegrateReview" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeIntegrateReview,
            ))
        }
        "mobile.workspaceGit.scopeIntegrateApply" => {
            mobile_conflicting_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeIntegrateApply,
            ))
        }
        "mobile.workspaceGit.scopeRecoveryState" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeRecoveryState,
            ))
        }
        "mobile.workspaceGit.scopeRecoveryReview" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeRecoveryReview,
            ))
        }
        "mobile.workspaceGit.scopeRecoveryApply" => {
            mobile_conflicting_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeRecoveryApply,
            ))
        }
        "mobile.workspaceGit.scopeSyncReview" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeSyncReview,
            ))
        }
        "mobile.workspaceGit.scopeSyncApply" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeSyncApply,
            ))
        }
        "mobile.workspaceGit.scopeStashList" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeStashList,
            ))
        }
        "mobile.workspaceGit.scopeStashPreview" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeStashPreview,
            ))
        }
        "mobile.workspaceGit.scopeStashReview" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeStashReview,
            ))
        }
        "mobile.workspaceGit.scopeStashApply" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitScopeStashApply,
            ))
        }
        "mobile.workspaceGit.stage" => mobile_conflicting_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceGitStage),
        ),
        "mobile.workspaceGit.stageBatch" => {
            mobile_conflicting_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitStageBatch,
            ))
        }
        "mobile.workspaceGit.hostedReviewCommentPage" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitHostedReviewCommentPage,
            ))
        }
        "mobile.workspaceGit.hostedReviewTask" => {
            mobile_conflicting_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitHostedReviewTask,
            ))
        }
        "mobile.workspaceGit.hostedReviewComment" => {
            mobile_conflicting_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitHostedReviewComment,
            ))
        }
        "mobile.workspaceGit.hostedReviewContent" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitHostedReviewContent,
            ))
        }
        "mobile.workspaceGit.hostedReviewBinding" => {
            mobile_conflicting_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitHostedReviewBinding,
            ))
        }
        "mobile.workspaceGit.hostedReviews" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitHostedReviews,
            ))
        }
        "mobile.workspaceGit.partialStageReview" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitPartialStageReview,
            ))
        }
        "mobile.workspaceGit.partialStageApply" => {
            mobile_conflicting_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitPartialStageApply,
            ))
        }
        "mobile.workspaceGit.branchList" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitBranchList,
            ))
        }
        "mobile.workspaceGit.branchWorkspace" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitBranchWorkspace,
            ))
        }
        "mobile.workspaceGit.branchRemoteReview" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitBranchRemoteReview,
            ))
        }
        "mobile.workspaceGit.remoteCheckoutReview" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitRemoteCheckoutReview,
            ))
        }
        "mobile.workspaceGit.branchRemoteApply" => {
            mobile_conflicting_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitBranchRemoteApply,
            ))
        }
        "mobile.workspaceGit.checkoutState" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitCheckoutState,
            ))
        }
        "mobile.workspaceGit.checkoutApply" => {
            mobile_conflicting_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitCheckoutApply,
            ))
        }
        "mobile.workspaceGit.branchMutate" => {
            mobile_conflicting_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitBranchMutate,
            ))
        }
        "mobile.workspaceGit.integrateState" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitIntegrateState,
            ))
        }
        "mobile.workspaceGit.integrate" => mobile_conflicting_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceGitIntegrate),
        ),
        "mobile.workspaceGit.stashList" => mobile_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceGitStashList),
        ),
        "mobile.workspaceGit.stashPreview" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitStashPreview,
            ))
        }
        "mobile.workspaceGit.discardReview" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitDiscardReview,
            ))
        }
        "mobile.workspaceGit.discard" => mobile_conflicting_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceGitDiscard),
        ),
        "mobile.workspaceGit.ignoreReview" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitIgnoreReview,
            ))
        }
        "mobile.workspaceGit.ignore" => mobile_conflicting_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceGitIgnore),
        ),
        "mobile.workspaceGit.stashSave" => mobile_conflicting_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceGitStashSave),
        ),
        "mobile.workspaceGit.stashApply" => {
            mobile_conflicting_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitStashApply,
            ))
        }
        "mobile.workspaceGit.stashDrop" => mobile_conflicting_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceGitStashDrop),
        ),
        "mobile.workspaceGit.stashPop" => mobile_conflicting_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceGitStashPop),
        ),
        "mobile.workspaceGit.commitPreview" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitCommitPreview,
            ))
        }
        "mobile.workspaceGit.commitPatch" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitCommitPatch,
            ))
        }
        "mobile.workspaceGit.commitMessage" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitCommitMessage,
            ))
        }
        "mobile.workspaceGit.commit" => mobile_conflicting_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceGitCommit),
        ),
        "mobile.workspaceGit.syncState" => mobile_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceGitSyncState),
        ),
        "mobile.workspaceGit.sync" => mobile_conflicting_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceGitSync),
        ),
        "mobile.workspaceGit.history" => mobile_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceGitHistory),
        ),
        "mobile.workspaceGit.fileHistory" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitFileHistory,
            ))
        }
        "mobile.workspaceGit.fileCompare" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitFileCompare,
            ))
        }
        "mobile.workspaceGit.blame" => mobile_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceGitBlame),
        ),
        "mobile.workspaceGit.archiveStart" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitArchiveStart,
            ))
        }
        "mobile.workspaceGit.archiveRead" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitArchiveRead,
            ))
        }
        "mobile.workspaceGit.archiveRelease" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitArchiveRelease,
            ))
        }
        "mobile.workspaceGit.openHostedReviewDiff" => {
            mobile_conflicting_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitOpenHostedReviewDiff,
            ))
        }
        "mobile.workspaceGit.retainedReviewDiff" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitRetainedReviewDiff,
            ))
        }
        "mobile.workspaceGit.compare" => mobile_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::WorkspaceGitCompare),
        ),
        "mobile.workspaceGit.revisionPatch" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitRevisionPatch,
            ))
        }
        "mobile.workspaceGit.aiReviewPrepare" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitAiReviewPrepare,
            ))
        }
        "mobile.workspaceGit.aiReviewGenerate" => {
            mobile_deferred_operation(MobileDeferredRoute::WorkspaceFile(
                MobileWorkspaceFileOperation::WorkspaceGitAiReviewGenerate,
            ))
        }
        "mobile.promptAttachment.read" => mobile_deferred_operation(
            MobileDeferredRoute::WorkspaceFile(MobileWorkspaceFileOperation::PromptAttachmentRead),
        ),

        "cliRegistration.status" => mobile_deferred_job(DeferredJobRoute::CliRegistration(
            CliRegistrationOperation::Status,
        )),
        "cliRegistration.install" => mobile_deferred_job(DeferredJobRoute::CliRegistration(
            CliRegistrationOperation::Install,
        )),
        "agentQuota.snapshot" => mobile_deferred_job(DeferredJobRoute::AgentQuota(
            AgentQuotaOperation::QuotaSnapshot,
        )),
        "agentUsage.snapshot" => mobile_deferred_job(DeferredJobRoute::AgentQuota(
            AgentQuotaOperation::UsageSnapshot,
        )),
        "agentUsage.nativeProfiles" => local_deferred_job(DeferredJobRoute::AgentQuota(
            AgentQuotaOperation::NativeUsageProfiles,
        )),
        "agentQuota.fetchClaudeTui" => mobile_deferred_job(DeferredJobRoute::AgentQuota(
            AgentQuotaOperation::FetchClaudeTui,
        )),
        "agentQuota.consumeCodexResetCredit" => mobile_deferred_job(DeferredJobRoute::AgentQuota(
            AgentQuotaOperation::ConsumeCodexResetCredit,
        )),
        "aiText.agentTitle.generate" => {
            mobile_deferred_job(DeferredJobRoute::AiText(AiTextOperation::AgentTitle))
        }
        "aiText.workspaceIdentity.generate" => {
            mobile_deferred_job(DeferredJobRoute::AiText(AiTextOperation::WorkspaceIdentity))
        }
        "aiText.speechMessage.generate" => {
            mobile_deferred_job(DeferredJobRoute::AiText(AiTextOperation::SpeechMessage))
        }
        "aiText.nativeSpeech.generate" => local_deferred_job(DeferredJobRoute::AiText(
            AiTextOperation::NativeSpeechMessage,
        )),
        "aiText.models.discover" => {
            local_deferred_job(DeferredJobRoute::AiText(AiTextOperation::DiscoverModels))
        }
        "aiText.agentWorkReport.testModel" => {
            local_deferred_job(DeferredJobRoute::AiText(AiTextOperation::TestSummaryModel))
        }
        "aiDictation.transcribe" => local_deferred_job(DeferredJobRoute::AiDictation(
            AiDictationOperation::LocalTranscribe,
        )),
        "aiDictation.nativeTranscribe" => local_deferred_job(DeferredJobRoute::AiDictation(
            AiDictationOperation::NativeRemoteTranscribe,
        )),
        "mobile.aiDictation.transcribe" => mobile_deferred_job(DeferredJobRoute::AiDictation(
            AiDictationOperation::MobileTranscribe,
        )),
        "workspace.createManaged" => mobile_conflicting_deferred_job(DeferredJobRoute::Workspace(
            WorkspaceDeferredOperation::CreateManaged,
        )),
        "workspace.runSetup" => local_conflicting_deferred_job(DeferredJobRoute::Workspace(
            WorkspaceDeferredOperation::RunSetup,
        )),
        "workspace.storageImpact" => mobile_deferred_job(DeferredJobRoute::Workspace(
            WorkspaceDeferredOperation::StorageImpact,
        )),
        "write" => mobile_conflicting_deferred_job(DeferredJobRoute::Terminal(
            TerminalDeferredOperation::Write,
        )),
        // A dedicated RPC keeps old Hosts fail-closed: they do not know this
        // verb and therefore cannot silently ignore owner identity fields.
        "agent.writeVerified" => local_conflicting_deferred_job(DeferredJobRoute::Terminal(
            TerminalDeferredOperation::WriteVerified,
        )),
        "agent.interruptVerified" => local_conflicting_deferred_job(DeferredJobRoute::Terminal(
            TerminalDeferredOperation::InterruptVerified,
        )),
        "mobile.agent.interruptVerified" => mobile_conflicting_deferred_job(
            DeferredJobRoute::Terminal(TerminalDeferredOperation::MobileInterruptVerified),
        ),
        "mobile.agent.steerVerified" => mobile_conflicting_deferred_job(
            DeferredJobRoute::Terminal(TerminalDeferredOperation::MobileSteerVerified),
        ),
        "terminal.writeObserved" => local_conflicting_deferred_job(DeferredJobRoute::Terminal(
            TerminalDeferredOperation::WriteObserved,
        )),
        "terminal.externalAttach.write" => local_conflicting_deferred_job(
            DeferredJobRoute::Terminal(TerminalDeferredOperation::WriteExternalAttach),
        ),
        "terminal.externalAttach.inspect"
        | "terminal.externalAttach.resize"
        | "terminal.resizeObserved" => LOCAL_CONFLICT,
        "terminal.externalAttach.read" => LOCAL,
        "terminal.pulse.configure" => local_conflicting_deferred_job(DeferredJobRoute::Terminal(
            TerminalDeferredOperation::PulseConfigure,
        )),
        "agentSkill.install" => {
            mobile_deferred_job(DeferredJobRoute::AgentSkill(AgentSkillOperation::Install))
        }
        "runtimeSettings.update" => conditional_deferred(
            ConditionalDeferredRoute::RuntimeSettingsUpdate(RuntimeSettingsUpdateSurface::Local),
        ),
        "mobile.runtimeSettings.update" => mobile_conditional_deferred(
            ConditionalDeferredRoute::RuntimeSettingsUpdate(RuntimeSettingsUpdateSurface::Mobile),
        ),
        "automation.policy" => {
            mobile_conditional_deferred(ConditionalDeferredRoute::AutomationPolicyShow)
        }
        "mobile.status.get" => {
            mobile_conditional_deferred(ConditionalDeferredRoute::MobileNetworkSnapshot)
        }

        "project.remove" => serialized_mobile(SerializedRuntimeMutation::RemoveProject),
        "tab.remove" => serialized_mobile(SerializedRuntimeMutation::RemoveTab),
        "workspace.removeManaged" => {
            serialized_mobile(SerializedRuntimeMutation::RemoveManagedWorkspace)
        }
        "workspace.removeManagedClean" => {
            serialized_local(SerializedRuntimeMutation::RemoveManagedWorkspace)
        }
        "workspace.sleep" => serialized_mobile(SerializedRuntimeMutation::SleepWorkspace),
        "workspace.archive" => serialized_mobile(SerializedRuntimeMutation::ArchiveWorkspace),

        "mobile.agentTerminal.catalog" => {
            mobile_deferred(DeferredReadRoute::MobileAgentTerminalCatalog)
        }
        "projectConfig.effective" => mobile_deferred(DeferredReadRoute::ProjectConfigEffective),
        "project.branches.list" => mobile_deferred(DeferredReadRoute::ProjectBranchesList),
        "workspace.repositoryWebUrl" => {
            mobile_deferred(DeferredReadRoute::WorkspaceRepositoryWebUrl)
        }
        "hostDirectory.list" => mobile_deferred(DeferredReadRoute::HostDirectoryList),

        "createOrAttach"
        | "terminal.observeExisting"
        | "terminal.recoverExistingWorker"
        | "layout.remove"
        | "layout.upsert"
        | "linkedReview.remove"
        | "linkedReview.upsert"
        | "orchestration.agentSpawn"
        | "orchestration.dispatch"
        | "orchestration.dispatchAccept"
        | "orchestration.run"
        | "orchestration.taskRecover"
        | "orchestration.terminalPrune"
        | "project.upsert"
        | "tab.upsert"
        | "tab.title.generate"
        | "tab.title.cas"
        | "tab.pin.cas"
        | "tab.scratch.ensure"
        | "tab.scratch.remove"
        | "tab.scratch.rename"
        | "tab.scratch.write"
        | "tab.transfer"
        | "workspace.upsert"
        | "workspaceActivity.remove"
        | "workspaceActivity.upsertAll"
        | "workspace.autoArchiveIdle"
        | "workspaceTag.assign"
        | "workspaceTag.unassign"
        | "workspaceTag.upsert"
        | "agent.terminateVerified" => LOCAL_CONFLICT,

        "tab.removeForWorkspace" => {
            serialized_local(SerializedRuntimeMutation::RemoveWorkspaceTabs)
        }
        "workspace.remove" => serialized_local(SerializedRuntimeMutation::RemoveWorkspace),
        "workspace.removeForProject" => {
            serialized_local(SerializedRuntimeMutation::RemoveProjectWorkspaces)
        }
        "workspace.switchBranch" => {
            serialized_local(SerializedRuntimeMutation::SwitchWorkspaceBranch)
        }
        "mobile.workspace.switchBranch" => {
            serialized_mobile(SerializedRuntimeMutation::SwitchWorkspaceBranch)
        }
        "mobile.workspace.checkoutRemoteBranch" => {
            serialized_mobile(SerializedRuntimeMutation::CheckoutRemoteBranch)
        }

        "agentPresence.list"
        | "agentActivity.list"
        | "agentActivity.markRead"
        | "agentActivity.markUnread"
        | "agentActivity.clear"
        | "agentProfile.launch"
        | "agentProfile.launchIdempotent"
        | "mobile.agentTerminal.open"
        | "mobile.agentTerminal.receipt"
        | "agentProfile.list"
        | "aiText.cancel"
        | "automation.cancel"
        | "automation.complete"
        | "automation.context"
        | "automation.export"
        | "automation.extend"
        | "automation.heartbeat"
        | "automation.list"
        | "automation.pause"
        | "automation.purge"
        | "automation.runs"
        | "automation.runShow"
        | "automation.show"
        | "automation.tags"
        | "automation.templates"
        | "automation.trash"
        | "automation.wait"
        | "configuration.apply"
        | "configuration.published"
        | "configuration.snapshot"
        | "configuration.transfer.cancel"
        | "configuration.transfer.chunk"
        | "configuration.transfer.commit"
        | "configuration.transfer.read"
        | "configuration.transfer.start"
        | "detach"
        | "hostDirectory.roots"
        | "layout.find"
        | "linkedReview.find"
        | "mobile.aiDictation.cancel"
        | "mobile.aiDictation.capabilities"
        | "mobile.cloudEnrollment.create"
        | "mobile.cloudSubscriptions.refresh"
        | "mobile.relayAuthorization.renew"
        | "mobile.runtimeSettings.get"
        | "mobile.gitFavorites.get"
        | "mobile.workspaceQuickOpen.stop"
        | "mobile.workspaceContent.cancel"
        | "mobile.workspaceFilename.cancel"
        | "mobile.workspaceWatch.stop"
        | "mobile.workspaceLanguage.cancel"
        | "mobile.workspaceGit.aiReviewProgress"
        | "mobile.workspaceGit.aiReviewCancel"
        | "project.clone.cancel"
        | "project.clone.list"
        | "project.clone.start"
        | "project.remove.preview"
        | "resize"
        | "setOutputPaused"
        | "status.get"
        | "tab.find"
        | "tab.list"
        | "terminal.driver.list"
        | "workbenchViewPrefs.get"
        | "workspace.find"
        | "workspace.list"
        | "workspaceCascade.preview"
        | "workspaceRelation.list" => MOBILE,

        _ => LOCAL,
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

const fn serialized_local(kind: SerializedRuntimeMutation) -> RequestRoutePolicy {
    RequestRoutePolicy {
        runtime_mutation: RuntimeMutationPolicy::Serialized(kind),
        ..LOCAL
    }
}

const fn serialized_mobile(kind: SerializedRuntimeMutation) -> RequestRoutePolicy {
    RequestRoutePolicy {
        mobile_allowed: true,
        ..serialized_local(kind)
    }
}

const fn mobile_deferred(route: DeferredReadRoute) -> RequestRoutePolicy {
    RequestRoutePolicy {
        mobile_allowed: true,
        deferred_read: Some(route),
        ..LOCAL
    }
}

const fn local_deferred(route: DeferredReadRoute) -> RequestRoutePolicy {
    RequestRoutePolicy {
        deferred_read: Some(route),
        ..LOCAL
    }
}

const fn mobile_conflicting_deferred_write(route: DeferredWriteRoute) -> RequestRoutePolicy {
    RequestRoutePolicy {
        mobile_allowed: true,
        runtime_mutation: RuntimeMutationPolicy::Conflicts,
        deferred_write: Some(route),
        ..LOCAL
    }
}

const fn mobile_coalesced_read(route: CoalescedReadRoute) -> RequestRoutePolicy {
    RequestRoutePolicy {
        mobile_allowed: true,
        coalesced_read: Some(route),
        ..LOCAL
    }
}

const fn mobile_deferred_job(route: DeferredJobRoute) -> RequestRoutePolicy {
    RequestRoutePolicy {
        mobile_allowed: true,
        deferred_job: Some(route),
        ..LOCAL
    }
}

const fn local_deferred_job(route: DeferredJobRoute) -> RequestRoutePolicy {
    RequestRoutePolicy {
        deferred_job: Some(route),
        ..LOCAL
    }
}

const fn mobile_conflicting_deferred_job(route: DeferredJobRoute) -> RequestRoutePolicy {
    RequestRoutePolicy {
        mobile_allowed: true,
        runtime_mutation: RuntimeMutationPolicy::Conflicts,
        deferred_job: Some(route),
        ..LOCAL
    }
}

const fn local_conflicting_deferred_job(route: DeferredJobRoute) -> RequestRoutePolicy {
    RequestRoutePolicy {
        runtime_mutation: RuntimeMutationPolicy::Conflicts,
        deferred_job: Some(route),
        ..LOCAL
    }
}

const fn conditional_deferred(route: ConditionalDeferredRoute) -> RequestRoutePolicy {
    RequestRoutePolicy {
        conditional_deferred: Some(route),
        ..LOCAL
    }
}

const fn mobile_conditional_deferred(route: ConditionalDeferredRoute) -> RequestRoutePolicy {
    RequestRoutePolicy {
        mobile_allowed: true,
        ..conditional_deferred(route)
    }
}

const fn mobile_deferred_operation(route: MobileDeferredRoute) -> RequestRoutePolicy {
    RequestRoutePolicy {
        mobile_allowed: true,
        mobile_deferred: Some(route),
        ..LOCAL
    }
}

const fn mobile_conflicting_deferred_operation(route: MobileDeferredRoute) -> RequestRoutePolicy {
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
