part of 'cross_project_tabs_screen.dart';

// ignore_for_file: invalid_use_of_protected_member

extension _CrossProjectTabsActions on _CrossProjectTabsScreenState {
  bool get _supportsContext {
    final client = ref.read(workspaceClientProvider(widget.hostId)).value;
    return client is MobileAgentContextClient &&
        (client as MobileAgentContextClient).supportsAgentContext;
  }

  String _newAgentMutationId() {
    final random = Random.secure();
    final nonce = List.generate(
      16,
      (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ).join();
    return 'mobile-tab-agent-$nonce';
  }

  Future<void> _refreshCatalog(String workspaceId) async {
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

  Future<void> _openWorkspaceFiles(
    MobileCodexWorkspaceClient client,
    WorkspaceSummary workspace,
  ) async {
    try {
      await openMobileWorkspaceFiles(
        context,
        client: client,
        hostId: widget.hostId,
        workspace: workspace,
      );
    } on Object catch (error, stackTrace) {
      _CrossProjectTabsScreenState._logger.warning(
        'Could not browse workspace files.',
        error,
        stackTrace,
      );
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: MobileText(
              'Could not browse files: {error}',
              values: {'error': error},
            ),
          ),
        );
      }
    }
  }

  Future<void> _showEntryActions(
    MobileExistingTabEntry entry, {
    required bool canRename,
    required bool canGenerateTitle,
    required bool canUseAutomaticTitle,
    required bool canPin,
  }) async {
    if (_closing || _showingActions || !mounted) return;
    final hostId = widget.hostId;
    final tab = entry.tab;
    _showingActions = true;
    String? action;
    try {
      action = await showModalBottomSheet<String>(
        context: context,
        useSafeArea: true,
        isScrollControlled: true,
        showDragHandle: true,
        builder: (sheetContext) => SafeArea(
          top: false,
          child: ConstrainedBox(
            constraints: BoxConstraints(
              maxHeight: MediaQuery.sizeOf(sheetContext).height * .78,
            ),
            child: ListView(
              shrinkWrap: true,
              children: <Widget>[
                ListTile(
                  title: Text(
                    tab.displayTitle,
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
                  leading: const Icon(Icons.copy),
                  title: const MobileText('Copy tab title'),
                  onTap: () => Navigator.of(sheetContext).pop('copyTitle'),
                ),
                if (tab.contextOwner != null && _supportsContext)
                  ListTile(
                    leading: const Icon(Icons.summarize_outlined),
                    title: const MobileText('View Agent Context'),
                    onTap: () => Navigator.of(sheetContext).pop('context'),
                  ),
                if (canPin && tab.canPin)
                  ListTile(
                    leading: Icon(
                      tab.isPinned ? Icons.push_pin : Icons.push_pin_outlined,
                    ),
                    title: MobileText(tab.isPinned ? 'Unpin Tab' : 'Pin Tab'),
                    enabled: !_pinning,
                    onTap: () => Navigator.of(sheetContext).pop('pin'),
                  ),
                if (canRename)
                  ListTile(
                    leading: const Icon(Icons.edit_outlined),
                    title: const MobileText('Rename Tab'),
                    onTap: () => Navigator.of(sheetContext).pop('rename'),
                  ),
                if (canGenerateTitle && tab.isTerminal)
                  ListTile(
                    leading: const Icon(Icons.auto_awesome_outlined),
                    title: MobileText(
                      tab.payload['agentTitleStatus'] == 'generating'
                          ? 'Generating title...'
                          : tab.isNamedByAlera
                          ? 'Regenerate Title'
                          : 'Generate Title',
                    ),
                    enabled: tab.payload['agentTitleStatus'] != 'generating',
                    onTap: () =>
                        Navigator.of(sheetContext).pop('generateTitle'),
                  ),
                if (canUseAutomaticTitle && tab.isNamedByUser)
                  ListTile(
                    leading: const Icon(Icons.restart_alt),
                    title: const MobileText('Use Automatic Title'),
                    onTap: () =>
                        Navigator.of(sheetContext).pop('useAutomaticTitle'),
                  ),
                if (tab.isTerminal)
                  MobileAgentLinkTile(hostId: hostId, tabId: tab.id),
                ListTile(
                  leading: const Icon(Icons.folder_outlined),
                  title: const MobileText('Open Workspace'),
                  onTap: () => Navigator.of(sheetContext).pop('openWorkspace'),
                ),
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
    } finally {
      if (mounted && widget.hostId == hostId) _showingActions = false;
    }
    if (!mounted ||
        widget.hostId != hostId ||
        action == null ||
        ModalRoute.of(context)?.isCurrent != true) {
      return;
    }
    switch (action) {
      case 'copyTitle':
        try {
          await Clipboard.setData(ClipboardData(text: tab.displayTitle));
          if (mounted) {
            ScaffoldMessenger.of(context)
                .showSnackBar(const SnackBar(content: MobileText('Copied')));
          }
        } on Object {
          if (mounted) {
            ScaffoldMessenger.of(context).showSnackBar(
              const SnackBar(content: MobileText('Could not copy')),
            );
          }
        }
      case 'context':
        await Navigator.of(context).push(
          MaterialPageRoute<void>(
            builder: (_) => MobileAgentContextScreen(
              hostId: hostId,
              title: tab.displayTitle,
              workspaceName: '${entry.projectName} / ${entry.workspace.name}',
              owner: tab.contextOwner,
            ),
          ),
        );
      case 'pin':
        await _togglePin(entry);
      case 'rename':
        await _renameEntry(entry);
      case 'generateTitle':
        await _generateTitle(entry);
      case 'useAutomaticTitle':
        await _useAutomaticTitle(entry);
      case 'openWorkspace':
        await Navigator.of(context).push(
          MaterialPageRoute<void>(
            builder: (_) => WorkspaceTabsScreen(
              hostId: hostId,
              workspace: entry.workspace,
              initialTabId: tab.id,
              initialTerminalSessionId: tab.terminalSessionId,
            ),
          ),
        );
        if (mounted && widget.hostId == hostId) {
          await _refreshCatalog(entry.workspace.id);
        }
      case 'close':
        await _closeEntry(entry);
    }
  }

  Future<void> _togglePin(MobileExistingTabEntry entry) async {
    if (_pinning || !mounted) return;
    setState(() => _pinning = true);
    try {
      await ref
          .read(
            tabsControllerProvider(widget.hostId, entry.workspace.id).notifier,
          )
          .setPinned(entry.tab, !entry.tab.isPinned);
      await _refreshCatalog(entry.workspace.id);
    } on Object catch (error, stackTrace) {
      _CrossProjectTabsScreenState._logger.warning(
        'Could not change Terminal pin.',
        error,
        stackTrace,
      );
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: MobileText(
              'Could not confirm pin: {error}',
              values: {'error': error},
            ),
          ),
        );
      }
    } finally {
      if (mounted) setState(() => _pinning = false);
    }
  }

  Future<void> _renameEntry(MobileExistingTabEntry entry) async {
    final title = await showDialog<String>(
      context: context,
      builder: (_) => AleraRenameDialog(
        title: mobileText(context, 'Rename Tab'),
        labelText: mobileText(context, 'Tab Title'),
        initialValue: entry.tab.displayTitle,
      ),
    );
    if (title == null || !mounted) return;
    try {
      await ref
          .read(
            tabsControllerProvider(widget.hostId, entry.workspace.id).notifier,
          )
          .renameTab(entry.tab, title);
      await _refreshCatalog(entry.workspace.id);
    } on Object catch (error, stackTrace) {
      _CrossProjectTabsScreenState._logger.warning(
        'Could not rename workspace tab.',
        error,
        stackTrace,
      );
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: MobileText(
              'Could not rename tab: {error}',
              values: {'error': error},
            ),
          ),
        );
      }
    }
  }

  Future<void> _generateTitle(MobileExistingTabEntry entry) async {
    final messenger = ScaffoldMessenger.of(context);
    try {
      await ref
          .read(
            tabsControllerProvider(widget.hostId, entry.workspace.id).notifier,
          )
          .generateTitle(entry.tab);
      await _refreshCatalog(entry.workspace.id);
    } on Object catch (error, stackTrace) {
      _CrossProjectTabsScreenState._logger.warning(
        'Could not generate agent title.',
        error,
        stackTrace,
      );
      if (messenger.mounted) {
        messenger.showSnackBar(
          SnackBar(
            content: MobileText(
              'Could not generate title: {error}',
              values: {'error': error},
            ),
          ),
        );
      }
    }
  }

  Future<void> _useAutomaticTitle(MobileExistingTabEntry entry) async {
    final messenger = ScaffoldMessenger.of(context);
    try {
      await ref
          .read(
            tabsControllerProvider(widget.hostId, entry.workspace.id).notifier,
          )
          .useAutomaticTitle(entry.tab);
      await _refreshCatalog(entry.workspace.id);
    } on Object catch (error, stackTrace) {
      _CrossProjectTabsScreenState._logger.warning(
        'Could not change the tab title.',
        error,
        stackTrace,
      );
      if (messenger.mounted) {
        messenger.showSnackBar(
          SnackBar(
            content: MobileText(
              'Could not change title: {error}',
              values: {'error': error},
            ),
          ),
        );
      }
    }
  }

  Future<void> _closeEntry(MobileExistingTabEntry entry) async {
    if (_closing || !mounted) return;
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
    if (confirmed != true || !mounted || widget.hostId != hostId || _closing) {
      return;
    }
    setState(() => _closing = true);
    try {
      final closed = await ref
          .read(tabsControllerProvider(hostId, entry.workspace.id).notifier)
          .closeTab(entry.tab);
      if (!closed || !mounted || widget.hostId != hostId) return;
      _warmTabs.remove(entry.tab.id);
      _drafts.remove(entry.tab.id);
      _replayCache.invalidateTabs([
        _cacheKey(entry.workspace.id, entry.tab.id),
      ]);
      if (_selectedTabId == entry.tab.id) {
        _selectedTabId = null;
        _requiredInitialSessionId = null;
      }
      ref.invalidate(workspaceListControllerProvider(hostId));
      await _refreshCatalog(entry.workspace.id);
    } on Object catch (error, stackTrace) {
      _CrossProjectTabsScreenState._logger.warning(
        'Could not close existing tab.',
        error,
        stackTrace,
      );
      if (messenger.mounted) {
        messenger.showSnackBar(
          SnackBar(
            content: MobileText(
              'Could not close tab: {error}',
              values: {'error': error},
            ),
          ),
        );
      }
    } finally {
      if (mounted && widget.hostId == hostId) {
        setState(() => _closing = false);
      }
    }
  }

  Future<void> _newAgent(MobileExistingTabEntry? activeEntry) async {
    if (_creating || _closing || !mounted) return;
    final hostId = widget.hostId;
    final messenger = ScaffoldMessenger.of(context);
    setState(() => _creating = true);
    MobileExistingTabsAgentSelection? selection;
    try {
      final client = await ref.read(workspaceClientProvider(hostId).future);
      if (!mounted || widget.hostId != hostId) return;
      if (client is! MobileAgentTerminalClient ||
          !(client as MobileAgentTerminalClient).supportsAgentTerminals) {
        throw UnsupportedError('Update the paired Host for Agent tabs.');
      }
      final agentClient = client as MobileAgentTerminalClient;
      final ({List<ProjectSummary> projects, List<WorkspaceSummary> workspaces})
      inventory;
      final MobileAgentTerminalCatalog catalog;
      if (client.supportsWorkspaceSidebarParity) {
        final (snapshot, choices) = await (
          client.workspaceSidebarSnapshot(),
          agentClient.listAgentTerminalChoices(),
        ).wait;
        inventory = (
          projects: snapshot.projects,
          workspaces: snapshot.workspaces,
        );
        catalog = choices;
      } else {
        final (projects, workspaces, choices) = await (
          client.listProjects(),
          client.listWorkspaces(),
          agentClient.listAgentTerminalChoices(),
        ).wait;
        inventory = (projects: projects, workspaces: workspaces);
        catalog = choices;
      }
      if (!mounted ||
          widget.hostId != hostId ||
          ModalRoute.of(context)?.isCurrent != true) {
        return;
      }
      final activeWorkspaces = inventory.workspaces
          .where(
            (workspace) =>
                !workspace.isArchived && workspace.status == 'active',
          )
          .toList();
      if (activeWorkspaces.isEmpty ||
          (catalog.installed.isEmpty && catalog.profiles.isEmpty)) {
        return;
      }
      selection = await showMobileExistingTabsNewAgentDialog(
        context,
        projects: inventory.projects,
        workspaces: activeWorkspaces,
        catalog: catalog,
        initialWorkspace: activeEntry?.workspace,
      );
      if (selection == null || !mounted || widget.hostId != hostId) return;
      final workspace = selection.workspace;
      final scope = (hostId, workspace.id);
      final registry = ref.read(mobilePendingAgentOpensProvider);
      final observed = await registry.restore(scope);
      if (!mounted || widget.hostId != hostId || observed != null) return;
      final pending = MobilePendingAgentOpen(
        selection.agent,
        _newAgentMutationId(),
      );
      if (!await registry.begin(scope, pending, retry: false)) return;
      String? openedTabId;
      var confirmed = false;
      try {
        final launch = await agentClient.openAgentTerminal(
          workspaceId: workspace.id,
          choice: selection.agent,
          clientMutationId: pending.mutationId,
        );
        if (launch.tabId.isEmpty ||
            launch.agentType != selection.agent.agentType) {
          throw StateError('Host did not confirm the selected Agent tab.');
        }
        openedTabId = launch.tabId;
        confirmed = true;
      } finally {
        await registry.finish(scope, pending, confirmed: confirmed);
      }
      if (!mounted || widget.hostId != hostId) return;
      widget.onWorkspaceVisited?.call(workspace.id);
      ref.invalidate(tabsControllerProvider(hostId, workspace.id));
      ref.invalidate(workspaceListControllerProvider(hostId));
      await _refreshCatalog(workspace.id);
      if (mounted && widget.hostId == hostId) {
        setState(() {
          _selectedTabId = openedTabId;
          _requiredInitialSessionId = null;
        });
      }
    } on Object catch (error, stackTrace) {
      _CrossProjectTabsScreenState._logger.warning(
        'Could not open agent in cross-project tabs.',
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
        setState(() => _creating = false);
      }
    }
  }
}
