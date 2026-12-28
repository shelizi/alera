import 'dart:async';
import 'dart:math';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera_mobile/src/features/runtime/domain/agent_profile_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/terminal/application/mobile_pending_agent_opens.dart';
import 'package:alera_mobile/src/features/terminal/application/tabs_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/application/workspace_tab_visit_cache.dart';
import 'package:alera_mobile/src/features/terminal/presentation/cross_project_tabs_screen.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_existing_tabs.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_existing_tabs_provider.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:alera_mobile/src/features/workbench/presentation/host_section_activity.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_existing_tabs_agent_dialog.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

/// What a person does with the terminals of a Host, wherever they are listed.
mixin MobileExistingTabActions<T extends ConsumerStatefulWidget>
    on ConsumerState<T> {
  static final _logger = Logger('MobileExistingTabActions');
  bool _opening = false;
  bool _mutating = false;
  bool _choosingAgent = false;

  String get tabsHostId;

  /// Whether something is being changed. Nothing else starts meanwhile.
  bool get changesTabs => _mutating;

  /// The page shows another Host now.
  void forgetTabActions() => _opening = _mutating = _choosingAgent = false;

  bool canOpenAgents(MobileWorkspaceClient? client) =>
      client is MobileAgentTerminalClient &&
      (client as MobileAgentTerminalClient).supportsAgentTerminals;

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
    final provider = mobileExistingTabsProvider(tabsHostId);
    // Reading it starts a scan of every worktree.
    if (!ref.exists(provider)) return;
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

  Future<void> openTab(MobileExistingTabEntry entry) async {
    if (_opening || _mutating) return;
    _opening = true;
    final messenger = ScaffoldMessenger.of(context);
    try {
      final client = await ref.read(terminalClientProvider(tabsHostId).future);
      if (!mounted) return;
      final tab = requireExistingTab(
        await client.listTabs(entry.workspace.id),
        entry,
      );
      if (!mounted || !HostSectionActivity.canNavigate(context)) return;
      final currentEntries =
          ref.read(mobileExistingTabsProvider(tabsHostId)).value?.entries ??
          const <MobileExistingTabEntry>[];
      final verifiedEntry = MobileExistingTabEntry(
        workspace: entry.workspace,
        tab: tab,
        projectName: entry.projectName,
        agent: entry.agent,
        activityAt: entry.activityAt,
      );
      final visited = <String>{entry.workspace.id};
      await Navigator.of(context).push(
        MaterialPageRoute<void>(
          builder: (_) => CrossProjectTabsScreen(
            hostId: tabsHostId,
            initialEntries: [
              for (final item in currentEntries)
                if (item.tab.id == tab.id) verifiedEntry else item,
              if (!currentEntries.any((item) => item.tab.id == tab.id))
                verifiedEntry,
            ],
            initialTabId: tab.id,
            initialTerminalSessionId: tab.terminalSessionId,
            onWorkspaceVisited: visited.add,
          ),
        ),
      );
      if (mounted) {
        unawaited(
          ref
              .read(mobileExistingTabsProvider(tabsHostId).notifier)
              .refreshChanges(visitedWorkspaceIds: visited),
        );
      }
    } on Object catch (error, stackTrace) {
      _logger.warning('Could not open existing terminal.', error, stackTrace);
      if (messenger.mounted) {
        messenger.showSnackBar(
          const SnackBar(
            content: MobileText(
              'Could not open terminal. Check the host connection and retry.',
            ),
          ),
        );
      }
    } finally {
      _opening = false;
    }
  }

  /// Closes the terminal of a listed Agent, which has only the id of its tab.
  Future<void> closeAgentTab({
    required WorkspaceSummary workspace,
    required String projectName,
    required String tabId,
    AgentPresenceSummary? agent,
  }) async {
    if (_opening || _mutating || !mounted) return;
    final messenger = ScaffoldMessenger.of(context);
    try {
      final client = await ref.read(terminalClientProvider(tabsHostId).future);
      final tab = (await client.listTabs(workspace.id)).singleWhere(
        (tab) =>
            tab.id == tabId &&
            tab.isTerminal &&
            (agent == null || tab.terminalSessionId == agent.terminalSessionId),
      );
      if (!mounted || !HostSectionActivity.canNavigate(context)) return;
      await closeTab(
        MobileExistingTabEntry(
          workspace: workspace,
          tab: tab,
          projectName: projectName,
          agent: agent,
        ),
      );
    } on Object catch (error, stackTrace) {
      _logger.warning('Could not find the tab to close.', error, stackTrace);
      if (messenger.mounted) {
        messenger.showSnackBar(
          const SnackBar(
            content: MobileText(
              'Could not close tab. Check the host connection and retry.',
            ),
          ),
        );
      }
    }
  }

  Future<void> closeTab(MobileExistingTabEntry entry) async {
    if (_opening || _mutating || !mounted) return;
    final hostId = tabsHostId;
    final messenger = ScaffoldMessenger.of(context);
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (dialogContext) => AleraConfirmDialog(
        title: mobileText(dialogContext, 'Close Tab'),
        message: entry.agent == null
            ? mobileText(
                dialogContext,
                'Close {title} in {project} / {workspace}?',
                {
                  'title': entry.tab.displayTitle,
                  'project': entry.projectName,
                  'workspace': entry.workspace.name,
                },
              )
            : mobileText(
                dialogContext,
                'Stop {agent} in {workspace} and close its terminal? Unsaved terminal work may be lost.',
                {'agent': entry.agentName, 'workspace': entry.workspace.name},
              ),
        confirmLabel: mobileText(dialogContext, 'Close'),
        cancelLabel: mobileText(dialogContext, 'Cancel'),
        destructive: true,
      ),
    );
    if (confirmed != true ||
        !mounted ||
        tabsHostId != hostId ||
        _opening ||
        _mutating) {
      return;
    }
    setState(() => _mutating = true);
    try {
      final terminalClient = await ref.read(
        terminalClientProvider(hostId).future,
      );
      if (!mounted || tabsHostId != hostId) return;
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
          _logger.fine(
            'Ignoring termination error while closing non-moved tab.',
            error,
            stackTrace,
          );
        }
      }
      if (!mounted || tabsHostId != hostId) return;
      final workspaceClient = await ref.read(
        workspaceClientProvider(hostId).future,
      );
      if (!mounted || tabsHostId != hostId) return;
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
      _logger.warning('Could not close existing tab.', error, stackTrace);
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
      if (mounted && tabsHostId == hostId) {
        setState(() => _mutating = false);
      }
    }
  }

  Future<void> newAgent() async {
    if (_opening || _mutating || _choosingAgent || !mounted) return;
    final hostId = tabsHostId;
    final messenger = ScaffoldMessenger.of(context);
    _choosingAgent = true;
    setState(() => _mutating = true);
    List<ProjectSummary>? projects;
    List<WorkspaceSummary>? activeWorkspaces;
    MobileAgentTerminalCatalog? catalog;
    try {
      final client = await ref.read(workspaceClientProvider(hostId).future);
      if (!mounted || tabsHostId != hostId) return;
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
          tabsHostId != hostId ||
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
      _logger.warning('Could not prepare New Agent dialog.', error, stackTrace);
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
      if (mounted && tabsHostId == hostId) {
        setState(() => _mutating = false);
      }
    }
    MobileExistingTabsAgentSelection? selection;
    try {
      if (projects == null ||
          activeWorkspaces == null ||
          catalog == null ||
          !mounted ||
          tabsHostId != hostId ||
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
      if (tabsHostId == hostId) {
        _choosingAgent = false;
      }
    }
    if (selection == null || !mounted || tabsHostId != hostId) return;
    await _launchAgentInWorkspace(
      workspace: selection.workspace,
      choice: selection.agent,
    );
  }

  Future<void> openAgentInWorktree(
    WorkspaceSummary workspace, {
    required String projectName,
  }) async {
    if (_opening || _mutating || _choosingAgent || !mounted) return;
    final hostId = tabsHostId;
    final messenger = ScaffoldMessenger.of(context);
    _choosingAgent = true;
    setState(() => _mutating = true);
    MobileAgentTerminalCatalog? catalog;
    try {
      final client = await ref.read(workspaceClientProvider(hostId).future);
      if (!mounted || tabsHostId != hostId) return;
      if (client is! MobileAgentTerminalClient ||
          !(client as MobileAgentTerminalClient).supportsAgentTerminals) {
        throw UnsupportedError('Update the paired Host for Agent tabs.');
      }
      catalog = await (client as MobileAgentTerminalClient)
          .listAgentTerminalChoices();
    } on Object catch (error, stackTrace) {
      _logger.warning(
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
      if (mounted && tabsHostId == hostId) {
        setState(() => _mutating = false);
      }
    }
    MobileAgentTerminalChoice? choice;
    try {
      if (catalog == null ||
          !mounted ||
          tabsHostId != hostId ||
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
      if (tabsHostId == hostId) {
        _choosingAgent = false;
      }
    }
    if (choice == null || !mounted || tabsHostId != hostId) return;
    await _launchAgentInWorkspace(workspace: workspace, choice: choice);
  }

  Future<void> _launchAgentInWorkspace({
    required WorkspaceSummary workspace,
    required MobileAgentTerminalChoice choice,
  }) async {
    if (_opening || _mutating || !mounted) return;
    final hostId = tabsHostId;
    final messenger = ScaffoldMessenger.of(context);
    final scope = (hostId, workspace.id);
    final registry = ref.read(mobilePendingAgentOpensProvider);
    setState(() => _mutating = true);
    String? openedTabId;
    try {
      final observed = await registry.restore(scope);
      if (!mounted || tabsHostId != hostId) return;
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
      if (!mounted || tabsHostId != hostId) return;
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
      if (!mounted || tabsHostId != hostId) return;
      ref.invalidate(tabsControllerProvider(hostId, workspace.id));
      ref.invalidate(workspaceListControllerProvider(hostId));
      await _refreshAfterWorkspaceMutation(workspace.id);
    } on Object catch (error, stackTrace) {
      _logger.warning('Could not open agent in worktree.', error, stackTrace);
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
      if (mounted && tabsHostId == hostId) {
        setState(() => _mutating = false);
      }
    }
    if (openedTabId == null ||
        !mounted ||
        tabsHostId != hostId ||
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
    if (mounted && tabsHostId == hostId) {
      await _refreshAfterWorkspaceMutation(workspace.id);
    }
  }
}
