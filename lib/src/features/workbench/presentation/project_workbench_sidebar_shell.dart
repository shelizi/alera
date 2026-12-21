part of 'project_workbench_sidebar.dart';

class const ProjectWorkbenchSidebar({
  super.key,
  final ManagementBotsRepository? botsStore,
  final ManagementBotNavigation? botNavigation,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<ProjectWorkbenchSidebar> createState() =>
      _ProjectWorkbenchSidebarState();
}

class _ProjectWorkbenchSidebarState
    extends ConsumerState<ProjectWorkbenchSidebar>
    with _WorkspaceSidebarActions, _ProjectWorkbenchSidebarActions {
  final FocusNode _searchFocus = FocusNode();
  double? _transientSidebarWidth;
  bool _showBots = false;

  @override
  void dispose() {
    _searchFocus.dispose();
    super.dispose();
  }

  ManagementBotWorktreeChoice? _currentBotWorktree(
    ManagementBotWorktree target,
  ) => resolveManagementBotWorktree(
    managementBotWorktreeChoices(ref.read(workbenchControllerProvider)),
    target,
  );

  Future<bool> _openBotWorktree(ManagementBotWorktree target) async {
    final choice = _currentBotWorktree(target);
    if (choice == null) return false;
    await ref
        .read(workbenchControllerProvider.notifier)
        .selectWorkspaceWithoutTerminal(
          project: choice.project,
          workspace: choice.workspace,
        );
    return true;
  }

  @override
  Widget build(BuildContext context) {
    final sidebar = ref.watch(
      workbenchControllerProvider.select(
        (state) => (
          activeProjectId: state.activeProjectId,
          activeTabIdByWorkspace: state.activeTabIdByWorkspace,
          activeWorkspaceId: state.activeWorkspaceId,
          bootstrapped: state.bootstrapped,
          collapsed: state.collapsed,
          supportsSections: state.supportsSections,
          sections: state.sections,
          projects: state.projects,
          searchQuery: state.searchQuery,
          tabsByWorkspace: state.tabsByWorkspace,
          viewPrefs: state.viewPrefs,
          workspacesByProject: state.workspacesByProject,
        ),
      ),
    );
    final state = WorkbenchState(
      supportsSections: sidebar.supportsSections,
      sections: sidebar.sections,
      projects: sidebar.projects,
      workspacesByProject: sidebar.workspacesByProject,
      tabsByWorkspace: sidebar.tabsByWorkspace,
      viewPrefs: sidebar.viewPrefs,
      activeProjectId: sidebar.activeProjectId,
      activeWorkspaceId: sidebar.activeWorkspaceId,
      bootstrapped: sidebar.bootstrapped,
      activeTabIdByWorkspace: sidebar.activeTabIdByWorkspace,
      searchQuery: sidebar.searchQuery,
      collapsed: sidebar.collapsed,
    );
    final controller = ref.read(workbenchControllerProvider.notifier);
    // A partial/older Host must not accept the Flutter drag at all. The
    // transfer capability is intentionally false until atomic live PTY
    // lifecycle, watcher reconciliation and restart semantics are ready.
    final terminalTransferSupported =
        ref
            .watch(workbenchTerminalTransferAvailabilityProvider)
            .asData
            ?.value ==
        true;
    final commands = _WorkbenchSidebarCommands(
      toggleSectionCollapsed: controller.toggleSectionCollapsed,
      deleteWorkspaceSection: controller.deleteWorkspaceSection,
      togglePinnedSectionCollapsed: controller.togglePinnedSectionCollapsed,
      toggleAllSectionCollapsed: controller.toggleAllSectionCollapsed,
      toggleProjectCollapsed: controller.toggleProjectCollapsed,
      reconcileProjectWorkspaces: controller.reconcileProjectWorkspaces,
      toggleParentWorkspaceCollapsed: controller.toggleParentWorkspaceCollapsed,
      toggleWorkspaceExpanded: controller.toggleWorkspaceExpanded,
      showWorkspaceSection: (workspace) =>
          showWorkspaceSectionDialog(context, controller, workspace),
      clearWorkspaceSection: (workspace) =>
          _clearSection(context, controller, workspace),
      setCollapsed: controller.setCollapsed,
      activateProject: controller.activateProject,
    );
    final workspaceFolderOpener = ref.read(workspaceFolderOpenerProvider);
    if (state.collapsed) {
      return _CollapsedSidebar(
        state: state,
        commands: commands,
        onAddProject: _addProject,
        onOpenSettings: () => unawaited(_openSettings()),
        onOpenGlobalAgents: () =>
            ref.read(globalAgentDashboardNavigationProvider.notifier).open(),
        onOpenAutomations: () => unawaited(_openAutomations()),
      );
    }
    final sidebarWidth = _transientSidebarWidth ?? state.viewPrefs.sidebarWidth;
    return SizedBox(
      width: sidebarWidth,
      child: Stack(
        children: <Widget>[
          Container(
            decoration: const BoxDecoration(
              color: AleraTokens.surfaceVariant,
              border: Border(
                right: BorderSide(color: AleraTokens.borderSubtle),
              ),
            ),
            child: Column(
              crossAxisAlignment: .stretch,
              children: <Widget>[
                SidebarBrandRow(
                  collapsed: false,
                  onToggleCollapsed: () =>
                      controller.setCollapsed(!state.collapsed),
                ),
                const Divider(height: 1, color: AleraTokens.borderSubtle),
                if (widget.botsStore != null && widget.botNavigation != null)
                  Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 6),
                    child: Wrap(
                      spacing: 4,
                      children: [
                        TextButton(
                          key: const Key('sidebar-projects-mode'),
                          onPressed: _showBots
                              ? () => setState(() => _showBots = false)
                              : null,
                          child: Text(context.tr('Projects')),
                        ),
                        TextButton(
                          key: const Key('sidebar-bots-mode'),
                          onPressed: _showBots
                              ? null
                              : () => setState(() => _showBots = true),
                          child: const Text('Bots'),
                        ),
                      ],
                    ),
                  ),
                if (_showBots &&
                    widget.botsStore != null &&
                    widget.botNavigation != null)
                  Expanded(
                    child: ManagementBotsPane(
                      store: widget.botsStore!,
                      navigation: widget.botNavigation!,
                      worktrees: managementBotWorktreeChoices(state),
                      isCurrentWorktree: (target) =>
                          _currentBotWorktree(target) != null,
                      onOpenWorktree: _openBotWorktree,
                    ),
                  ),
                if (!_showBots) ...[
                  SidebarSearchBar(
                    initialQuery: state.searchQuery,
                    focusNode: _searchFocus,
                    onChanged: controller.setSearchQuery,
                    hintText: 'Search workspaces',
                  ),
                  WorkbenchSidebarToolbar(
                    onAddWorkspace: _createWorkspaceForActiveProject,
                  ),
                  const Divider(height: 1, color: AleraTokens.borderSubtle),
                  Expanded(
                    // One ticker for every agent spinner in the list.
                    child: AgentRunSpinnerScope(
                      child: state.projects.isEmpty
                          ? _EmptyProjectsView(onAddProject: _addProject)
                          : _SidebarBody(
                              state: state,
                              commands: commands,
                              onOpenWorkspace: _openWorkspace,
                              onOpenWorkspaceFolder: openWorkspaceFolder,
                              onOpenWorkspaceExternally:
                                  openWorkspaceExternally,
                              onCopyWorkspacePath: copyWorkspacePath,
                              onOpenWorkspaceInBrowser: openWorkspaceInBrowser,
                              onSleepWorkspace: sleepWorkspace,
                              onSleepProject: sleepProject,
                              onArchiveWorkspace: archiveWorkspace,
                              onRestoreWorkspace: restoreWorkspace,
                              onCreateWorkspace: _createWorkspace,
                              onOpenProjectSettings: _openProjectSettings,
                              onDeleteWorkspace: _deleteWorkspace,
                              onRenameProject: _renameProject,
                              onRemoveProject: _removeProject,
                              onRenameWorkspace: _renameWorkspace,
                              onSetWorkspacePinned: _setWorkspacePinned,
                              onSetWorkspaceTreePinned: _setWorkspaceTreePinned,
                              onManageWorkspaceTags: _manageWorkspaceTags,
                              onSetWorkspaceParent: _setWorkspaceParent,
                              onClearWorkspaceParent: _clearWorkspaceParent,
                              fileManagerLabel:
                                  workspaceFolderOpener.fileManagerLabel,
                              onSelectTerminal: _selectTerminal,
                              onCloseTerminal: _closeTerminal,
                              onTransferTerminalTab: !terminalTransferSupported
                                  ? null
                                  : (data, destination) async {
                                      Workspace? source;
                                      for (final workspaces
                                          in state.workspacesByProject.values) {
                                        for (final workspace in workspaces) {
                                          if (workspace.id ==
                                              data.workspaceId) {
                                            source = workspace;
                                            break;
                                          }
                                        }
                                        if (source != null) break;
                                      }
                                      if (source == null) {
                                        throw StateError(
                                          'Source Terminal workspace no longer exists.',
                                        );
                                      }
                                      final String receiptId;
                                      try {
                                        receiptId = await controller
                                            .transferTerminalTab(
                                              source: source,
                                              destination: destination,
                                              tabId: data.tabId,
                                            );
                                      } on TerminalTransferOutcomeUnknownException catch (
                                        error
                                      ) {
                                        if (!mounted) return;
                                        // Timeout/disconnect is *not*
                                        // failure. The original mutation
                                        // may already have committed.
                                        ScaffoldMessenger.maybeOf(
                                          context,
                                        )?.showSnackBar(
                                          SnackBar(
                                            duration: const Duration(
                                              seconds: 20,
                                            ),
                                            content: Text(
                                              error.hostRecoveryRequired
                                                  ? 'Host found incomplete or conflicting Terminal transfer evidence (receipt, workspace owner, or live PTY). Keep the pending record; do not close, restart, or move this tab until recovery.'
                                                  : 'Terminal move status is unknown. Do not move or close the tab until the Host confirms its current workspace.',
                                            ),
                                            action: SnackBarAction(
                                              label: 'Check status',
                                              onPressed: () {
                                                unawaited(
                                                  controller
                                                      .confirmUnknownTerminalTransfer(
                                                        data.tabId,
                                                      )
                                                      .then<void>((confirmed) {
                                                        if (!mounted) return;
                                                        AleraToast.publish(
                                                          message: confirmed
                                                              ? 'Host confirmed the Terminal move and both layouts were refreshed.'
                                                              : 'No pending Terminal move was found.',
                                                        );
                                                      })
                                                      .catchError((
                                                        Object error,
                                                      ) {
                                                        AleraToast.publish(
                                                          message:
                                                              'Terminal status is still unknown: $error',
                                                        );
                                                      }),
                                                );
                                              },
                                            ),
                                          ),
                                        );
                                        return;
                                      }
                                      if (!mounted) return;
                                      ScaffoldMessenger.maybeOf(
                                        context,
                                      )?.showSnackBar(
                                        SnackBar(
                                          duration: const Duration(seconds: 10),
                                          content: Text(
                                            'Terminal moved to ${destination.name}. '
                                            'The running shell keeps its original directory.',
                                          ),
                                          action: SnackBarAction(
                                            label: 'Undo',
                                            onPressed: () {
                                              unawaited(
                                                controller
                                                    .undoTerminalTransfer(
                                                      tabId: data.tabId,
                                                      expectedMutationId:
                                                          receiptId,
                                                    )
                                                    .catchError((Object error) {
                                                      AleraToast.publish(
                                                        message:
                                                            'Could not undo Terminal move: $error',
                                                      );
                                                    }),
                                              );
                                            },
                                          ),
                                        ),
                                      );
                                    },
                            ),
                    ),
                  ),
                ],
                const Divider(height: 1, color: AleraTokens.borderSubtle),
                _SidebarFooter(
                  onAddProject: _addProject,
                  onOpenSettings: () => unawaited(_openSettings()),
                  onOpenGlobalAgents: () => ref
                      .read(globalAgentDashboardNavigationProvider.notifier)
                      .open(),
                  onOpenAutomations: () => unawaited(_openAutomations()),
                ),
              ],
            ),
          ),
          Positioned(
            right: 0,
            top: 0,
            bottom: 0,
            child: SidebarResizeHandle(
              currentWidth: sidebarWidth,
              onResize: (width) {
                setState(() {
                  _transientSidebarWidth = width.clamp(
                    AleraTokens.sidebarMinWidth,
                    AleraTokens.sidebarMaxWidth,
                  );
                });
              },
              onResizeEnd: (width) {
                controller.setSidebarWidth(width);
                setState(() => _transientSidebarWidth = null);
              },
            ),
          ),
        ],
      ),
    );
  }
}
