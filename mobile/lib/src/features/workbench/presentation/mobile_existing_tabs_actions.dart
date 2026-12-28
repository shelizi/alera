part of 'mobile_existing_tabs_screen.dart';

// ignore_for_file: invalid_use_of_protected_member

extension _MobileExistingTabsActions on _MobileExistingTabsScreenState {
  String _newAgentMutationId() {
    final random = Random.secure();
    final nonce = List.generate(
      16,
      (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ).join();
    return 'mobile-tab-agent-$nonce';
  }

  Future<void> _refreshAfterWorkspaceMutation(String workspaceId) async {
    if (!mounted) return;
    final provider = mobileExistingTabsProvider(widget.hostId);
    final current = ref.read(provider);
    if (current is AsyncData && !current.isLoading) {
      await ref
          .read(provider.notifier)
          .refreshChanges(visitedWorkspaceId: workspaceId);
    } else {
      ref.invalidate(provider);
    }
  }

  Future<({List<ProjectSummary> projects, List<WorkspaceSummary> workspaces})>
  _loadProjectsAndWorkspaces(MobileWorkspaceClient client) async {
    if (client.supportsWorkspaceSidebarParity) {
      final snapshot = await client.workspaceSidebarSnapshot();
      return (projects: snapshot.projects, workspaces: snapshot.workspaces);
    }
    final (projects, workspaces) = await (
      client.listProjects(),
      client.listWorkspaces(),
    ).wait;
    return (projects: projects, workspaces: workspaces);
  }

  Future<void> _closeTab(MobileExistingTabEntry entry) async {
    if (_opening || _mutating || !mounted) return;
    final hostId = widget.hostId;
    final messenger = ScaffoldMessenger.of(context);
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (dialogContext) => AleraConfirmDialog(
        title: mobileText(dialogContext, 'Close Tab'),
        message: mobileText(
          dialogContext,
          'Close {title} in {project} / {workspace}?',
          {
            'title': entry.tab.displayTitle,
            'project': entry.projectName,
            'workspace': entry.workspace.name,
          },
        ),
        confirmLabel: mobileText(dialogContext, 'Close'),
        cancelLabel: mobileText(dialogContext, 'Cancel'),
        destructive: true,
      ),
    );
    if (confirmed != true ||
        !mounted ||
        widget.hostId != hostId ||
        _opening ||
        _mutating) {
      return;
    }
    setState(() => _mutating = true);
    try {
      final terminalClient = await ref.read(
        terminalClientProvider(hostId).future,
      );
      if (!mounted || widget.hostId != hostId) return;
      final tab = requireExistingTab(
        await terminalClient.listTabs(entry.workspace.id),
        entry,
      );
      if (tab.hasTransferEvidence) {
        throw StateError('Open the moved terminal and close it from its tab.');
      }
      if (tab.isTerminal) {
        try {
          if (terminalClient is MobileObservedTerminalTermination) {
            await (terminalClient as MobileObservedTerminalTermination)
                .terminateObservedTerminal(tab);
          } else {
            await terminalClient.terminateSession(tab.terminalSessionId);
          }
        } on Object catch (error, stackTrace) {
          _MobileExistingTabsScreenState._logger.fine(
            'Ignoring termination error while closing non-moved tab.',
            error,
            stackTrace,
          );
        }
      }
      if (!mounted || widget.hostId != hostId) return;
      final workspaceClient = await ref.read(
        workspaceClientProvider(hostId).future,
      );
      if (!mounted || widget.hostId != hostId) return;
      if (workspaceClient is MobileObservedTabRemoval) {
        await (workspaceClient as MobileObservedTabRemoval).removeObservedTab(
          tab,
        );
      } else {
        await workspaceClient.removeTab(tab.id);
      }
      ref.read(workspaceTabVisitCacheProvider).forgetTab((
        hostId,
        entry.workspace.id,
      ), tab.id);
      ref.invalidate(tabsControllerProvider(hostId, entry.workspace.id));
      ref.invalidate(workspaceListControllerProvider(hostId));
      await _refreshAfterWorkspaceMutation(entry.workspace.id);
    } on Object catch (error, stackTrace) {
      _MobileExistingTabsScreenState._logger.warning(
        'Could not close existing tab.',
        error,
        stackTrace,
      );
      if (messenger.mounted) {
        messenger.showSnackBar(
          SnackBar(
            content: const MobileText(
              'Could not close tab. Check the host connection and retry.',
            ),
          ),
        );
      }
    } finally {
      if (mounted && widget.hostId == hostId) {
        setState(() => _mutating = false);
      }
    }
  }

  Future<void> _showEntryActions(
    MobileExistingTabEntry entry, {
    required bool canOpenAgent,
  }) async {
    if (_opening || _mutating || !mounted) return;
    final hostId = widget.hostId;
    final action = await showModalBottomSheet<String>(
      context: context,
      useSafeArea: true,
      isScrollControlled: true,
      showDragHandle: true,
      builder: (sheetContext) => SafeArea(
        top: false,
        child: ConstrainedBox(
          constraints: BoxConstraints(
            maxHeight: MediaQuery.sizeOf(sheetContext).height * .72,
          ),
          child: ListView(
            shrinkWrap: true,
            children: <Widget>[
              ListTile(
                title: Text(
                  entry.tab.displayTitle,
                  maxLines: 3,
                  overflow: .ellipsis,
                  style: Theme.of(sheetContext).textTheme.titleMedium,
                ),
                subtitle: Text(
                  '${entry.projectName} / ${entry.workspace.name}',
                  maxLines: 2,
                  overflow: .ellipsis,
                ),
              ),
              const Divider(height: 1),
              ListTile(
                leading: const Icon(Icons.open_in_new),
                title: const MobileText('Open Tab'),
                onTap: () => Navigator.of(sheetContext).pop('open'),
              ),
              if (canOpenAgent)
                ListTile(
                  leading: const Icon(Icons.smart_toy_outlined),
                  title: const MobileText('Open Agent in This Worktree'),
                  onTap: () =>
                      Navigator.of(sheetContext).pop('openAgentInWorktree'),
                ),
              MobileAgentLinkTile(hostId: hostId, tabId: entry.tab.id),
              ListTile(
                leading: const Icon(Icons.close),
                title: const MobileText('Close Tab'),
                onTap: () => Navigator.of(sheetContext).pop('close'),
              ),
            ],
          ),
        ),
      ),
    );
    if (!mounted || widget.hostId != hostId || action == null) return;
    switch (action) {
      case 'open':
        await _open(entry);
      case 'openAgentInWorktree':
        await _openAgentInWorktree(
          entry.workspace,
          projectName: entry.projectName,
        );
      case 'close':
        await _closeTab(entry);
    }
  }

  Future<void> _newAgent() async {
    if (_opening || _mutating || _choosingAgent || !mounted) return;
    final hostId = widget.hostId;
    final messenger = ScaffoldMessenger.of(context);
    _choosingAgent = true;
    setState(() => _mutating = true);
    List<ProjectSummary>? projects;
    List<WorkspaceSummary>? activeWorkspaces;
    MobileAgentTerminalCatalog? catalog;
    try {
      final client = await ref.read(workspaceClientProvider(hostId).future);
      if (!mounted || widget.hostId != hostId) return;
      if (client is! MobileAgentTerminalClient ||
          !(client as MobileAgentTerminalClient).supportsAgentTerminals) {
        throw UnsupportedError('Update the paired Host for Agent tabs.');
      }
      final agentClient = client as MobileAgentTerminalClient;
      final (inventory, loadedCatalog) = await (
        _loadProjectsAndWorkspaces(client),
        agentClient.listAgentTerminalChoices(),
      ).wait;
      if (!mounted ||
          widget.hostId != hostId ||
          !HostSectionActivity.canNavigate(context)) {
        return;
      }
      projects = inventory.projects;
      activeWorkspaces = inventory.workspaces
          .where(
            (workspace) =>
                !workspace.isArchived && workspace.status == 'active',
          )
          .toList();
      catalog = loadedCatalog;
    } on Object catch (error, stackTrace) {
      _MobileExistingTabsScreenState._logger.warning(
        'Could not prepare New Agent dialog.',
        error,
        stackTrace,
      );
      if (messenger.mounted) {
        messenger.showSnackBar(
          SnackBar(
            content: MobileText(
              'Could not open agent: {error}',
              values: {'error': error},
            ),
          ),
        );
      }
    } finally {
      if (mounted && widget.hostId == hostId) {
        setState(() => _mutating = false);
      }
    }
    MobileExistingTabsAgentSelection? selection;
    try {
      if (projects == null ||
          activeWorkspaces == null ||
          catalog == null ||
          !mounted ||
          widget.hostId != hostId ||
          !HostSectionActivity.canNavigate(context)) {
        return;
      }
      if (activeWorkspaces.isEmpty) {
        if (messenger.mounted) {
          messenger.showSnackBar(
            const SnackBar(
              content: MobileText('No active worktrees available.'),
            ),
          );
        }
        return;
      }
      if (catalog.installed.isEmpty && catalog.profiles.isEmpty) {
        if (messenger.mounted) {
          messenger.showSnackBar(
            const SnackBar(
              content: MobileText('No Agent CLIs detected on this Host'),
            ),
          );
        }
        return;
      }
      selection = await showMobileExistingTabsNewAgentDialog(
        context,
        projects: projects,
        workspaces: activeWorkspaces,
        catalog: catalog,
      );
    } finally {
      if (widget.hostId == hostId) {
        _choosingAgent = false;
      }
    }
    if (selection == null || !mounted || widget.hostId != hostId) return;
    await _launchAgentInWorkspace(
      workspace: selection.workspace,
      choice: selection.agent,
    );
  }

  Future<void> _openAgentInWorktree(
    WorkspaceSummary workspace, {
    required String projectName,
  }) async {
    if (_opening || _mutating || _choosingAgent || !mounted) return;
    final hostId = widget.hostId;
    final messenger = ScaffoldMessenger.of(context);
    _choosingAgent = true;
    setState(() => _mutating = true);
    MobileAgentTerminalCatalog? catalog;
    try {
      final client = await ref.read(workspaceClientProvider(hostId).future);
      if (!mounted || widget.hostId != hostId) return;
      if (client is! MobileAgentTerminalClient ||
          !(client as MobileAgentTerminalClient).supportsAgentTerminals) {
        throw UnsupportedError('Update the paired Host for Agent tabs.');
      }
      catalog = await (client as MobileAgentTerminalClient)
          .listAgentTerminalChoices();
    } on Object catch (error, stackTrace) {
      _MobileExistingTabsScreenState._logger.warning(
        'Could not load Host Agents for worktree.',
        error,
        stackTrace,
      );
      if (messenger.mounted) {
        messenger.showSnackBar(
          SnackBar(
            content: MobileText(
              'Could not open agent: {error}',
              values: {'error': error},
            ),
          ),
        );
      }
    } finally {
      if (mounted && widget.hostId == hostId) {
        setState(() => _mutating = false);
      }
    }
    MobileAgentTerminalChoice? choice;
    try {
      if (catalog == null ||
          !mounted ||
          widget.hostId != hostId ||
          !HostSectionActivity.canNavigate(context)) {
        return;
      }
      choice = await showMobileWorktreeAgentPickerSheet(
        context,
        projectName: projectName,
        workspace: workspace,
        catalog: catalog,
      );
    } finally {
      if (widget.hostId == hostId) {
        _choosingAgent = false;
      }
    }
    if (choice == null || !mounted || widget.hostId != hostId) return;
    await _launchAgentInWorkspace(workspace: workspace, choice: choice);
  }

  Future<void> _launchAgentInWorkspace({
    required WorkspaceSummary workspace,
    required MobileAgentTerminalChoice choice,
  }) async {
    if (_opening || _mutating || !mounted) return;
    final hostId = widget.hostId;
    final messenger = ScaffoldMessenger.of(context);
    final scope = (hostId, workspace.id);
    final registry = ref.read(mobilePendingAgentOpensProvider);
    setState(() => _mutating = true);
    String? openedTabId;
    try {
      final observed = await registry.restore(scope);
      if (!mounted || widget.hostId != hostId) return;
      if (observed != null) {
        if (messenger.mounted) {
          messenger.showSnackBar(
            SnackBar(
              content: MobileText(
                observed.running ? 'Agent open is already in progress.' : 'An Agent open is pending in this worktree. Open the workspace to review it.',
              ),
            ),
          );
        }
        return;
      }
      final client = await ref.read(workspaceClientProvider(hostId).future);
      if (!mounted || widget.hostId != hostId) return;
      if (client is! MobileAgentTerminalClient ||
          !(client as MobileAgentTerminalClient).supportsAgentTerminals) {
        throw UnsupportedError('Update the paired Host for Agent tabs.');
      }
      final pending = MobilePendingAgentOpen(choice, _newAgentMutationId());
      if (!await registry.begin(scope, pending, retry: false)) {
        return;
      }
      var confirmed = false;
      try {
        final launch = await (client as MobileAgentTerminalClient)
            .openAgentTerminal(
              workspaceId: workspace.id,
              choice: choice,
              clientMutationId: pending.mutationId,
            );
        if (launch.tabId.isEmpty || launch.agentType != choice.agentType) {
          throw StateError('Host did not confirm the selected Agent tab.');
        }
        openedTabId = launch.tabId;
        confirmed = true;
      } finally {
        await registry.finish(scope, pending, confirmed: confirmed);
      }
      if (!mounted || widget.hostId != hostId) return;
      ref.invalidate(tabsControllerProvider(hostId, workspace.id));
      ref.invalidate(workspaceListControllerProvider(hostId));
      await _refreshAfterWorkspaceMutation(workspace.id);
    } on Object catch (error, stackTrace) {
      _MobileExistingTabsScreenState._logger.warning(
        'Could not open agent in worktree.',
        error,
        stackTrace,
      );
      if (messenger.mounted) {
        messenger.showSnackBar(
          SnackBar(
            content: MobileText(
              'Could not open agent: {error}',
              values: {'error': error},
            ),
          ),
        );
      }
    } finally {
      if (mounted && widget.hostId == hostId) {
        setState(() => _mutating = false);
      }
    }
    if (openedTabId == null ||
        !mounted ||
        widget.hostId != hostId ||
        !HostSectionActivity.canNavigate(context)) {
      return;
    }
    await Navigator.of(context).push(
      MaterialPageRoute<void>(
        builder: (_) => WorkspaceTabsScreen(
          hostId: hostId,
          workspace: workspace,
          initialTabId: openedTabId,
          selectFallbackTab: false,
        ),
      ),
    );
    if (mounted && widget.hostId == hostId) {
      await _refreshAfterWorkspaceMutation(workspace.id);
    }
  }
}
