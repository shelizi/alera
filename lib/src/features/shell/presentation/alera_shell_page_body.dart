part of 'alera_shell_page.dart';

class _AleraShellPageBodyState extends ConsumerState<_AleraShellPageBody>
    with WidgetsBindingObserver {
  String? _lastErrorMessage;
  late final WorkbenchGitRepositoryLifecycleMonitor _gitRepositoryMonitor;
  late final RuntimeHostClient _mcpRuntimeHostClient;
  late final _botNavigation = ManagementBotNavigation(
    onChatsNamed: (labels) =>
        ref.read(managementBotTabsProvider.notifier).rename(labels),
    onChatsRemoved: (ids) =>
        ref.read(managementBotTabsProvider.notifier).closeAll(ids),
  )..addListener(_openBotChat);
  final String _mcpWindowId = const Uuid().v4();
  StreamSubscription<RuntimeHostEvent>? _mcpUiSubscription;
  Timer? _mcpUiRegistrationRetry;
  AppLifecycleListener? _mcpUiFront;
  Future<void>? _mcpUiRegistrationInFlight;
  int _mcpUiRegistrationFailures = 0;
  int _mcpUiConnectionGeneration = 0;
  Future<void> _mcpUiQueue = Future<void>.value();

  void _openBotChat() {
    final target = _botNavigation.value;
    if (target != null &&
        identical(ref.read(runtimeHostClientProvider), target.host)) {
      _showBotChat(target.sessionId, target.label);
    }
  }

  void _showBotChat(String id, [String label = '']) {
    ref.read(globalAgentDashboardNavigationProvider.notifier).close();
    ref.read(managementBotTabsProvider.notifier).open(id, label: label);
  }

  void _showRoom() => _showBotChat(ManagementBotTab.roomId);

  @override
  void initState() {
    super.initState();
    // Flutter/Riverpod cannot safely use ref.read() from State.dispose().
    // Keep the same Host client for this Shell's final MCP unregister.
    _mcpRuntimeHostClient = ref.read(runtimeHostClientProvider);
    _gitRepositoryMonitor = WorkbenchGitRepositoryLifecycleMonitor(
      refreshProject: (projectId) async {
        await ref
            .read(workbenchControllerProvider.notifier)
            .refreshProjectGitRepository(projectId);
      },
      onError: (error) =>
          Logger('AleraGitRepositoryDetection')
              .fine('Automatic Git repository re-detection failed: $error'),
    );
    WidgetsBinding.instance.addObserver(this);
    WidgetsBinding.instance.addPostFrameCallback((_) async {
      if (!mounted) return;
      final controller = ref.read(workbenchControllerProvider.notifier);
      await controller.bootstrap();
      if (!mounted) return;
      _gitRepositoryMonitor.selectProject(
        ref.read(workbenchControllerProvider).activeProject,
      );

      // Test-only navigation: the Windows E2E runner keeps its SQLite profile
      // separate from the installed app, but a new process normally starts on
      // Welcome without a selected workspace. Automated PTY handoff tests
      // must not click an unrelated window on a mixed-DPI remote desktop.
      // Both independent compile-time gates must be enabled explicitly.
      const autoSelectE2ETerminal =
          String.fromEnvironment('ALERA_E2E_DESKTOP') == '1' &&
          bool.fromEnvironment('ALERA_E2E_AUTO_SELECT_TERMINAL');
      if (autoSelectE2ETerminal) {
        const workspaceId = 'alera-e2e-shared-window-workspace';
        const tabId = 'alera-e2e-shared-window-editor';
        // The project/workspace watchers hydrate asynchronously *after*
        // bootstrap() returns. Poll only this isolated test run, with a firm
        // deadline rather than blindly assuming the first snapshot is ready.
        var available = false;
        for (var attempt = 0; attempt < 100 && mounted; attempt++) {
          available = ref
              .read(workbenchControllerProvider)
              .workspacesByProject
              .values
              .expand((workspaces) => workspaces)
              .any((workspace) => workspace.id == workspaceId);
          if (available) break;
          await Future<void>.delayed(const Duration(milliseconds: 150));
        }
        if (!mounted) return;
        if (!available) {
          final state = ref.read(workbenchControllerProvider);
          Logger('AleraE2ETerminalBootstrap').warning(
            'E2E workspace was not hydrated after bootstrap '
            'projects=${state.projects.length} '
            'workspace_groups=${state.workspacesByProject.length} '
            'error_present=${state.error != null}',
          );
        } else {
          await controller.selectWorkspaceTab(
            workspaceId: workspaceId,
            tabId: tabId,
          );
          Logger('AleraE2ETerminalBootstrap')
              .info('E2E test workspace selected');
        }
      }
      if (!mounted) return;
      // Register this Flutter Shell as MCP-command-ready only after its
      // initial Workbench selection completes. In isolated two-window E2E,
      // registering beforehand raced a startup selectWorkspaceTab against
      // MCP open_file, causing a second-window UI timeout. The production
      // path has no test auto-selection and still registers after bootstrap.
      _startMcpUiBridge();
    });
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) {
      _gitRepositoryMonitor.onAppResumed();
    }
  }

  @override
  void dispose() {
    _stopMcpUiBridge();
    WidgetsBinding.instance.removeObserver(this);
    _gitRepositoryMonitor.dispose();
    _botNavigation.dispose();
    super.dispose();
  }

  Future<void> _refreshGitRepository(
    Project project, {
    bool announceResult = true,
  }) async {
    try {
      final result = await ref
          .read(workbenchControllerProvider.notifier)
          .refreshProjectGitRepository(project.id);
      if (!mounted || !announceResult) return;
      AleraToast.show(
        context,
        message: result.isGitRepository
            ? 'Git repository detected'
            : 'No Git repository found',
      );
    } catch (error) {
      if (mounted) {
        AleraToast.show(
          context,
          message: 'Git repository detection failed: $error',
          tone: AleraToastTone.error,
        );
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    ref.listen<Project?>(
      workbenchControllerProvider.select((state) => state.activeProject),
      (_, project) => _gitRepositoryMonitor.selectProject(project),
    );
    // Asking for a Workspace/Tab from any UI returns to its workbench, also
    // for the one behind the page; toggling Dashboard itself leaves its
    // selection intact.
    ref.listen(
      workbenchControllerProvider.select(
        (state) => (
          workspaceId: state.activeWorkspaceId,
          tabId: state.activeWorkspaceTab?.id,
          asked: state.showRequests,
        ),
      ),
      (before, now) {
        final chats = ref.read(managementBotTabsProvider.notifier);
        if (before?.tabId case final closed?
            when before!.asked == now.asked &&
                before.workspaceId == now.workspaceId &&
                !ref
                    .read(workbenchControllerProvider)
                    .tabsFor(now.workspaceId ?? '')
                    .any((tab) => tab.id == closed)) {
          if (chats.returnFrom(closed)) return;
        }
        if (ref.read(globalAgentDashboardNavigationProvider)) {
          ref.read(globalAgentDashboardNavigationProvider.notifier).close();
        }
        chats.showWorkspace(now.tabId);
      },
    );
    final dashboardOpen = ref.watch(globalAgentDashboardNavigationProvider);
    final botChatVisible = ref.watch(
      managementBotTabsProvider.select((state) => state.visible),
    );
    final botChatOpen = botChatVisible && !dashboardOpen;
    final pinnedChat = ManagementBotTabStrip(covered: dashboardOpen);
    ref.watch(terminalHostWarmupCoordinatorProvider);
    ref.watch(runtimeAgentStatusSyncProvider);
    ref.watch(agentActivitySyncProvider);
    // Keep the native hook receiver and Host presence forwarding alive while
    // the real desktop Shell exists. Without these listeners the installed
    // Claude/Codex Stop hook never makes the recipient injection-ready.
    ref.watch(agentHookReceiverLifecycleCoordinatorProvider);
    ref.watch(agentStatusHostForwarderProvider);
    ref.watch(agentHookInstallerCoordinatorProvider);
    ref.watch(agentStatusNotificationCoordinatorProvider);
    ref.watch(managementRoomNoticeCoordinatorProvider);
    ref.watch(managementOpenAgentsSyncProvider);
    ref.watch(managementLeadStartProvider);
    ref.watch(workspacePullRequestMonitorControllerProvider.notifier);
    ref.watch(workspacePullRequestFailureNotificationCoordinatorProvider);
    ref.watch(agentAwakeCoordinatorProvider);
    ref.watch(keepAliveCoordinatorProvider);
    ref.watch(terminalRuntimeExitCoordinatorProvider);
    ref.watch(workspaceActivityCoordinatorProvider);
    ref.watch(terminalRuntimeActiveWorkspaceCoordinatorProvider);
    ref.watch(workspaceActivityPersistenceCoordinatorProvider);
    ref.watch(workbenchArchiveSweepCoordinatorProvider);
    ref.watch(workbenchGitAutoFetchCoordinatorProvider);
    ref.watch(workspaceLanguageIntelligencePrewarmCoordinatorProvider);
    final shell = ref.watch(
      workbenchControllerProvider.select((state) {
        final workspace = state.activeWorkspace;
        return (
          activeProject: state.activeProject,
          activeWorkspace: workspace,
          bootstrapped: state.bootstrapped,
          collapsed: state.collapsed,
          error: state.error,
          hasProjects: state.projects.isNotEmpty,
          layout: workspace == null ? null : state.layoutFor(workspace.id),
          tabs: workspace == null
              ? const <WorkspaceTabRecord>[]
              : state.tabsFor(workspace.id),
          tabsByWorkspace: state.tabsByWorkspace,
          viewPrefs: state.viewPrefs,
        );
      }),
    );
    // Prune acknowledgements whose terminal session was closed. Listening
    // instead of mutating inside build keeps provider writes out of the
    // widget life-cycle; the provider starts empty, so there is nothing to
    // prune until tabs actually change.
    ref.listen<Map<String, List<WorkspaceTabRecord>>>(
      workbenchControllerProvider.select((state) => state.tabsByWorkspace),
      (_, tabsByWorkspace) {
        ref
            .read(
              workbenchTabCompletionAcknowledgementsControllerProvider.notifier,
            )
            .retainTerminalSessions(<String>{
              for (final tabs in tabsByWorkspace.values)
                for (final tab in tabs)
                  if (tab.kind == WorkspaceTabKind.terminal)
                    tab.terminalSessionId,
            });
      },
    );
    final error = shell.error;
    if (error != null && error != _lastErrorMessage) {
      _lastErrorMessage = error;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted) {
          return;
        }
        _showError(error);
      });
    }

    final project = shell.activeProject;
    final workspace = shell.activeWorkspace;
    final controller = ref.read(workbenchControllerProvider.notifier);
    final defaultCodeOpenTarget = ref
        .watch(settingsControllerProvider)
        .editor
        .codeOpenTarget;
    final canSelectSourceControlRoot = project != null;
    final sourceControlScope = WorkspaceSourceControlScope.resolve(
      project: project,
      workspace: workspace,
      prefs: shell.viewPrefs,
    );

    final content = AleraAppMenuScope(
      child: Scaffold(
        body: KeyboardShortcutsScope(
          child: LayoutBuilder(
            builder: (context, constraints) {
              final maxContextSidebarWidth = _maxContextSidebarWidth(
                shellWidth: constraints.maxWidth,
                collapsed: shell.collapsed,
                prefs: shell.viewPrefs,
              );
              final showContextSidebar =
                  workspace != null &&
                  maxContextSidebarWidth >= AleraTokens.sidebarCollapsedWidth;
              return Column(
                children: <Widget>[
                  Expanded(
                    child: Row(
                      crossAxisAlignment: .stretch,
                      children: <Widget>[
                        ProjectWorkbenchSidebar(botNavigation: _botNavigation),
                        Expanded(
                          child: Column(
                            children: [
                              Expanded(
                                key: const Key('alera-work-area'),
                                // Keep Editor/Terminal widgets mounted while a page
                                // covers them; PTYs are not recreated.
                                child: Stack(
                                  fit: StackFit.expand,
                                  children: [
                                    ExcludeFocus(
                                      excluding: dashboardOpen,
                                      child: Offstage(
                                        offstage: dashboardOpen,
                                        child: TickerMode(
                                          enabled: !dashboardOpen,
                                          child: WorkbenchCoverScope(
                                            covered: botChatVisible,
                                            pinned: pinnedChat,
                                            child: _buildContent(
                                              bootstrapped: shell.bootstrapped,
                                              hasProjects: shell.hasProjects,
                                              project: project,
                                              workspace: workspace,
                                              sourceControlScope:
                                                  sourceControlScope,
                                              tabs: shell.tabs,
                                              layout: shell.layout,
                                            ),
                                          ),
                                        ),
                                      ),
                                    ),
                                    if (dashboardOpen)
                                      const GlobalAgentDashboardPage(),
                                    if (botChatOpen)
                                      const Positioned.fill(
                                        top: WorkbenchCoverScope.tabsHeight,
                                        child: ManagementBotChatPage(),
                                      ),
                                  ],
                                ),
                              ),
                            ],
                          ),
                        ),
                        if (workspace != null && showContextSidebar)
                          WorkspaceContextSidebar(
                            workspace: workspace,
                            prefs: shell.viewPrefs,
                            maxWidth: maxContextSidebarWidth,
                            sourceControlScope: sourceControlScope,
                            isWorkspaceGitRepository:
                                project?.isGitRepository ?? false,
                            onRefreshRepository: project == null
                                ? null
                                : () => _refreshGitRepository(
                                    project,
                                    announceResult: sourceControlScope == null,
                                  ),
                            focusedSourceControlRoot: canSelectSourceControlRoot
                                ? shell
                                      .viewPrefs
                                      .sourceControlRootByWorkspaceId[workspace
                                      .id]
                                : null,
                            onToggleVisible:
                                controller.toggleRightSidebarVisible,
                            onResize: controller.setRightSidebarWidth,
                            onSetContextPanelTab: controller.setContextPanelTab,
                            onSetExplorerMode: controller.setExplorerMode,
                            onSetShowHiddenFiles: controller.setShowHiddenFiles,
                            onSetGitDiffViewMode: controller.setGitDiffViewMode,
                            onSetGitDiffGroupMode:
                                controller.setGitDiffGroupMode,
                            onSwitchBranch: project == null
                                ? null
                                : (branch) async {
                                    // Do not switch the outer project's branch
                                    // when a nested repository is selected.
                                    if (sourceControlScope != null &&
                                        !sourceControlScope.isWorkspaceRoot) {
                                      await ref
                                          .read(gitBackendProvider)
                                          .checkoutBranch(
                                            path: sourceControlScope.path,
                                            branch: branch,
                                          );
                                      ref.invalidate(
                                        workspaceSourceControlControllerProvider(
                                          sourceControlScope.path,
                                        ),
                                      );
                                    } else {
                                      await controller
                                          .switchBranchOrSelectWorktree(
                                            project: project,
                                            workspace: workspace,
                                            branch: branch,
                                          );
                                    }
                                  },
                            onFocusSourceControlFolder:
                                canSelectSourceControlRoot
                                ? (relativePath) {
                                    return controller.focusSourceControlFolder(
                                      workspace: workspace,
                                      relativePath: relativePath,
                                    );
                                  }
                                : null,
                            onClearSourceControlRoot: canSelectSourceControlRoot
                                ? () {
                                    controller.clearFocusedSourceControlFolder(
                                      workspace: workspace,
                                    );
                                  }
                                : null,
                            onOpenFile: (relativePath) {
                              unawaited(
                                _openWorkspaceFile(
                                  workspace: workspace,
                                  relativePath: relativePath,
                                ),
                              );
                            },
                            onOpenFileBeside: (relativePath) {
                              unawaited(
                                controller.openFileTabBeside(
                                  workspace: workspace,
                                  relativePath: relativePath,
                                  preview: false,
                                ),
                              );
                            },
                            onOpenFilePermanently: (relativePath) {
                              unawaited(
                                _openWorkspaceFile(
                                  workspace: workspace,
                                  relativePath: relativePath,
                                ),
                              );
                            },
                            onOpenFileInAlera:
                                defaultCodeOpenTarget == CodeOpenTarget.external
                                ? (relativePath) {
                                    unawaited(
                                      _openWorkspaceFile(
                                        workspace: workspace,
                                        relativePath: relativePath,
                                        targetOverride: CodeOpenTarget.alera,
                                      ),
                                    );
                                  }
                                : null,
                            onOpenGitDiff:
                                ({
                                  relativePath,
                                  area,
                                  gitDiffRoot,
                                  required scope,
                                  preview = false,
                                }) {
                                  return controller.openGitDiffTab(
                                    workspace: workspace,
                                    relativePath: relativePath,
                                    area: area,
                                    scope: scope,
                                    gitDiffRoot: gitDiffRoot,
                                    preview: preview,
                                  );
                                },
                            onOpenGitCommitDiff:
                                ({
                                  relativePath,
                                  oldPath,
                                  required scope,
                                  gitDiffRoot,
                                  required commitOid,
                                  parentOid,
                                  required compareRef,
                                  subject,
                                  message,
                                  preview = false,
                                }) {
                                  return controller.openGitCommitDiffTab(
                                    workspace: workspace,
                                    relativePath: relativePath,
                                    oldPath: oldPath,
                                    scope: scope,
                                    gitDiffRoot: gitDiffRoot,
                                    commitOid: commitOid,
                                    parentOid: parentOid,
                                    compareRef: compareRef,
                                    subject: subject,
                                    message: message,
                                    preview: preview,
                                  );
                                },
                            onOpenGitDiffBeside:
                                ({
                                  relativePath,
                                  area,
                                  gitDiffRoot,
                                  required scope,
                                  preview = false,
                                }) {
                                  return controller.openGitDiffTab(
                                    workspace: workspace,
                                    relativePath: relativePath,
                                    area: area,
                                    scope: scope,
                                    gitDiffRoot: gitDiffRoot,
                                    preview: preview,
                                    beside: true,
                                  );
                                },
                            onOpenGitCommitDiffBeside:
                                ({
                                  relativePath,
                                  oldPath,
                                  required scope,
                                  gitDiffRoot,
                                  required commitOid,
                                  parentOid,
                                  required compareRef,
                                  subject,
                                  message,
                                  preview = false,
                                }) {
                                  return controller.openGitCommitDiffTab(
                                    workspace: workspace,
                                    relativePath: relativePath,
                                    oldPath: oldPath,
                                    scope: scope,
                                    gitDiffRoot: gitDiffRoot,
                                    commitOid: commitOid,
                                    parentOid: parentOid,
                                    compareRef: compareRef,
                                    subject: subject,
                                    message: message,
                                    preview: preview,
                                    beside: true,
                                  );
                                },
                            onOpenSearchMatch: (target) {
                              unawaited(() async {
                                final result = await ref
                                    .read(workspaceFileOpenCoordinatorProvider)
                                    .open<WorkspaceTabRecord>(
                                      workspace: workspace,
                                      relativePath: target.relativePath,
                                      line: target.line,
                                      column: target.column,
                                      targetOverride: target.beside
                                          ? CodeOpenTarget.alera
                                          : null,
                                      openInAlera:
                                          ({
                                            required workspace,
                                            required relativePath,
                                            required preview,
                                          }) => target.beside
                                          ? controller.openEditorTabBeside(
                                              workspace: workspace,
                                              relativePath: relativePath,
                                              preview: preview,
                                            )
                                          : controller.openEditorTab(
                                              workspace: workspace,
                                              relativePath: relativePath,
                                              preview: preview,
                                            ),
                                    );
                                final tab = result.internalValue;
                                if (tab == null) return;
                                ref
                                    .read(editorSessionRegistryProvider)
                                    .reveal(
                                      tab.id,
                                      WorkspaceEditorRevealTarget(
                                        line: target.line,
                                        column: target.column,
                                        matchLength: target.matchLength,
                                      ),
                                    );
                              }());
                            },
                            onOpenReference: (match) async {
                              final tab = await controller.openEditorTab(
                                workspace: workspace,
                                relativePath: match.relativePath,
                                preview: false,
                              );
                              ref
                                  .read(editorSessionRegistryProvider)
                                  .reveal(
                                    tab.id,
                                    WorkspaceEditorRevealTarget(
                                      line: match.line,
                                      column: match.column,
                                      matchLength: match.matchLength,
                                    ),
                                  );
                            },
                            onPathMoved:
                                (oldRelativePath, newRelativePath) async {
                                  await controller.syncFileTabsAfterPathMove(
                                    workspace: workspace,
                                    oldRelativePath: oldRelativePath,
                                    newRelativePath: newRelativePath,
                                  );
                                  ref
                                      .read(editorSessionRegistryProvider)
                                      .updateDocumentPathsAfterMove(
                                        workspacePath: workspace.path,
                                        oldRelativePath: oldRelativePath,
                                        newRelativePath: newRelativePath,
                                      );
                                  controller.syncSourceControlRootAfterPathMove(
                                    workspace: workspace,
                                    oldRelativePath: oldRelativePath,
                                    newRelativePath: newRelativePath,
                                  );
                                },
                          ),
                      ],
                    ),
                  ),
                  AgentQuotaStatusBar(
                    trailing: Row(
                      mainAxisSize: .min,
                      children: <Widget>[
                        if (workspace != null && sourceControlScope != null)
                          Flexible(
                            fit: .loose,
                            child: WorkspaceBranchStatusBarControl(
                              workspace: workspace,
                              sourceControlScope: sourceControlScope,
                              onOpenCommitGraph: () => unawaited(
                                controller.openGitHistoryTab(
                                  workspace: workspace,
                                  gitDiffRoot: sourceControlScope.relativeRoot,
                                ),
                              ),
                              onRenameBranch: (oldBranch, newBranch) async {
                                final path = sourceControlScope.path;
                                final git = ref.read(gitBackendProvider);
                                await git.renameBranch(
                                  path: path,
                                  oldName: oldBranch,
                                  newName: newBranch,
                                );
                                // Renaming the primary checkout's current
                                // branch must also update Alera's Workspace
                                // record, not merely the Git ref.
                                if (sourceControlScope.isWorkspaceRoot &&
                                    workspace.isMain &&
                                    project?.isGitRepository == true &&
                                    await git.currentBranch(path) ==
                                        newBranch) {
                                  await ref
                                      .read(workspaceServiceProvider)
                                      .ensureMainWorkspace(project!);
                                }
                                controller.renameBranchFavorite(
                                  scopeKey: branchFavoritesScopeKey(
                                    workspace.projectId,
                                    sourceControlScope.relativeRoot,
                                  ),
                                  oldBranch: oldBranch,
                                  newBranch: newBranch,
                                );
                                ref.invalidate(
                                  workspaceSourceControlControllerProvider(
                                    path,
                                  ),
                                );
                              },
                              onCompareWithCurrentBranch: (branch) async {
                                final snapshot =
                                    await BranchCompareCurrentService(
                                      ref.read(gitBackendProvider),
                                    ).prepare(
                                      path: sourceControlScope.path,
                                      compareBranch: branch,
                                    );
                                if (!mounted ||
                                    ref
                                            .read(workbenchControllerProvider)
                                            .activeWorkspaceId !=
                                        workspace.id) {
                                  return;
                                }
                                await controller.openGitBranchCompareTab(
                                  workspace: workspace,
                                  gitDiffRoot: sourceControlScope.relativeRoot,
                                  baseRef: snapshot.baseRef,
                                  headRef: snapshot.headRef,
                                  headOid: snapshot.headOid,
                                  mergeBaseOid: snapshot.mergeBaseOid,
                                );
                              },
                              onSwitchBranch: (branch) async {
                                if (sourceControlScope.isWorkspaceRoot) {
                                  await controller.switchBranchOrSelectWorktree(
                                    project: project!,
                                    workspace: workspace,
                                    branch: branch,
                                  );
                                } else {
                                  await ref
                                      .read(gitBackendProvider)
                                      .checkoutBranch(
                                        path: sourceControlScope.path,
                                        branch: branch,
                                      );
                                }
                                if (mounted) {
                                  ref.invalidate(
                                    workspaceSourceControlControllerProvider(
                                      sourceControlScope.path,
                                    ),
                                  );
                                }
                              },
                            ),
                          ),
                        const LanguageIntelligenceStatusBarControl(),
                        const ResourceStatusBarControl(),
                        const KeepAliveStatusBarControl(),
                        const RuntimeHostStatusBarControl(),
                        ManagementAgentDock(
                          onShowChat: _showBotChat,
                          onShowRoom: _showRoom,
                        ),
                      ],
                    ),
                  ),
                ],
              );
            },
          ),
        ),
      ),
    );
    return ManagementAnywhereShortcutScope(child: content);
  }

  Future<void> _openWorkspaceFile({
    required Workspace workspace,
    required String relativePath,
    bool preview = false,
    CodeOpenTarget? targetOverride,
  }) async {
    await ref
        .read(workspaceFileOpenCoordinatorProvider)
        .open<WorkspaceTabRecord>(
          workspace: workspace,
          relativePath: relativePath,
          preview: preview,
          targetOverride: targetOverride,
          openInAlera:
              ({required workspace, required relativePath, required preview}) =>
                  ref
                      .read(workbenchControllerProvider.notifier)
                      .openFileTab(
                        workspace: workspace,
                        relativePath: relativePath,
                        preview: preview,
                      ),
        );
  }

  Future<bool> _confirmCloseTabs(
    List<WorkspaceTabRecord> tabs,
    List<String> tabIds,
  ) {
    return confirmCloseWorkspaceTabs(context, ref, tabs, tabIds);
  }

  void _showError(String message) {
    AleraToast.show(context, message: message, tone: .error);
  }
}
