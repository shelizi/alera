import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/feedback/alera_empty_state.dart';
import 'package:alera_mobile/src/design_system/forms/alera_search_field.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:alera_mobile/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_dashboard.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_search_index.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_list_visit_cache.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_list_visit_view.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_dashboard_actions.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_dashboard_launch_dialog.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_existing_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_context_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_history_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_agent_run_groups.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:alera_mobile/src/features/workbench/presentation/agent_identity_icon.dart';
import 'package:alera_mobile/src/features/workbench/presentation/agent_run_state_indicator.dart';
import 'package:alera_mobile/src/features/workbench/presentation/host_section_activity.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

/// Live cross-project Agent overview for one paired Host.
class const MobileAgentDashboardScreen({
  super.key,
  required final String hostId,
  final VoidCallback? onFindExistingTab,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<MobileAgentDashboardScreen> createState() =>
      _MobileAgentDashboardScreenState();
}

class _MobileAgentDashboardScreenState
    extends ConsumerState<MobileAgentDashboardScreen> {
  static final _logger = Logger('MobileAgentDashboardScreen');
  final _query = TextEditingController();
  bool _opening = false;
  bool _mutating = false;
  DashboardAgentLaunchRequest? _pendingLaunch;
  WorkspaceListData? _indexedSnapshot;
  MobileAgentDashboardIndex? _dashboardIndex;

  List<MobileAgentDashboardGroup> _groups(
    WorkspaceListData data,
    String query,
  ) {
    if (!identical(_indexedSnapshot, data)) {
      _indexedSnapshot = data;
      _dashboardIndex = MobileAgentDashboardIndex(
        workspaces: data.workspaces,
        projects: data.projects,
        presence: data.agentPresence,
      );
    }
    return _dashboardIndex!.search(query);
  }

  @override
  void dispose() {
    _query.dispose();
    super.dispose();
  }

  Future<void> _openAgent(MobileAgentDashboardEntry entry) async {
    if (_opening || _mutating) return;
    _opening = true;
    final messenger = ScaffoldMessenger.of(context);
    try {
      final client = await ref.read(
        terminalClientProvider(widget.hostId).future,
      );
      final tabs = await client.listTabs(entry.workspace.id);
      final status = entry.presence;
      requireDashboardAgentTab(tabs, status);
      if (!mounted || !HostSectionActivity.canNavigate(context)) return;
      await Navigator.of(context).push(
        MaterialPageRoute<void>(
          builder: (_) => WorkspaceTabsScreen(
            hostId: widget.hostId,
            workspace: entry.workspace,
            initialTabId: status.tabId,
            initialTerminalSessionId: status.terminalSessionId,
            selectFallbackTab: false,
          ),
        ),
      );
    } on Object catch (error, stackTrace) {
      _logger.warning('Could not open dashboard agent.', error, stackTrace);
      if (messenger.mounted) {
        messenger.showSnackBar(
          SnackBar(content: Text('Could not open agent: $error')),
        );
      }
    } finally {
      _opening = false;
    }
  }

  Future<void> _closeAgent(MobileAgentDashboardEntry entry) async {
    if (_mutating || _opening) return;
    setState(() => _mutating = true);
    final messenger = ScaffoldMessenger.of(context);
    try {
      final confirmed = await showDialog<bool>(
        context: context,
        builder: (_) => AleraConfirmDialog(
          title: 'Close Agent Terminal',
          message:
              'Stop ${entry.agentName} in ${entry.workspace.name} and close its terminal? Unsaved terminal work may be lost.',
          confirmLabel: 'Close Terminal',
          destructive: true,
        ),
      );
      if (confirmed != true || !mounted) return;
      final terminal = await ref.read(
        terminalClientProvider(widget.hostId).future,
      );
      if (!mounted) return;
      final workspace = await ref.read(
        workspaceClientProvider(widget.hostId).future,
      );
      if (!mounted) return;
      await closeDashboardAgent(
        terminalClient: terminal,
        workspaceClient: workspace,
        presence: entry.presence,
      );
      if (mounted) {
        ref.invalidate(workspaceListControllerProvider(widget.hostId));
      }
      if (messenger.mounted) {
        messenger.showSnackBar(
          const SnackBar(content: Text('Agent terminal closed')),
        );
      }
    } on Object catch (error, stackTrace) {
      _logger.warning('Could not close dashboard agent.', error, stackTrace);
      if (messenger.mounted) {
        messenger.showSnackBar(
          SnackBar(content: Text('Could not close agent: $error')),
        );
      }
    } finally {
      if (mounted) setState(() => _mutating = false);
    }
  }

  Future<void> _interruptAgent(MobileAgentDashboardEntry entry) async {
    if (_mutating || _opening) return;
    setState(() => _mutating = true);
    final messenger = ScaffoldMessenger.of(context);
    try {
      final confirmed = await showDialog<bool>(
        context: context,
        builder: (_) => AleraConfirmDialog(
          title: 'Interrupt Agent',
          message:
              'Interrupt the current task of ${entry.agentName} in ${entry.workspace.name}? The Terminal stays open.',
          confirmLabel: 'Interrupt',
        ),
      );
      if (confirmed != true || !mounted) return;
      final terminal = await ref.read(
        terminalClientProvider(widget.hostId).future,
      );
      if (!mounted) return;
      await interruptDashboardAgent(
        terminalClient: terminal,
        presence: entry.presence,
      );
      if (messenger.mounted) {
        messenger.showSnackBar(
          const SnackBar(
            content: Text('Interrupt sent. Waiting for Agent status.'),
          ),
        );
      }
    } on Object catch (error, stackTrace) {
      _logger.warning(
        'Could not interrupt dashboard agent.',
        error,
        stackTrace,
      );
      if (messenger.mounted) {
        messenger.showSnackBar(
          SnackBar(content: Text('Interrupt not confirmed: $error')),
        );
      }
    } finally {
      if (mounted) {
        ref.invalidate(workspaceListControllerProvider(widget.hostId));
        setState(() => _mutating = false);
      }
    }
  }

  Future<void> _launchAgent(WorkspaceListData data) async {
    if (_mutating || _opening) return;
    setState(() => _mutating = true);
    final messenger = ScaffoldMessenger.of(context);
    try {
      final client = await ref.read(
        workspaceClientProvider(widget.hostId).future,
      );
      if (!mounted) return;
      if (!client.supportsWorkspaceMutations ||
          !client.supportsIdempotentAgentProfileLaunch) {
        throw UnsupportedError(
          'Update Alera on this Host for safe agent launch.',
        );
      }
      final request = _pendingLaunch;
      if (request == null) {
        final profiles = await client.listAgentProfiles();
        if (!mounted || !HostSectionActivity.canNavigate(context)) return;
        if (profiles.isEmpty) {
          throw StateError('Create an Agent Profile on the desktop first.');
        }
        final draft = await showDashboardAgentLaunchDialog(
          context,
          data: data,
          profiles: profiles,
        );
        if (draft == null || !mounted) return;
        _pendingLaunch = draft;
      }
      final launch = await _pendingLaunch!.submit(client);
      _pendingLaunch = null;
      if (mounted) {
        ref.invalidate(workspaceListControllerProvider(widget.hostId));
      }
      if (messenger.mounted) {
        messenger.showSnackBar(
          SnackBar(
            content: Text(
              'Agent started: ${agentDisplayName(launch.agentType)}',
            ),
          ),
        );
      }
    } on Object catch (error, stackTrace) {
      _logger.warning('Could not launch dashboard agent.', error, stackTrace);
      if (mounted) {
        ref.invalidate(workspaceListControllerProvider(widget.hostId));
      }
      if (messenger.mounted) {
        messenger.showSnackBar(
          SnackBar(content: Text('Could not confirm launch: $error')),
        );
      }
    } finally {
      if (mounted) setState(() => _mutating = false);
    }
  }

  Future<void> _discardPendingLaunch() async {
    if (_mutating || _pendingLaunch == null) return;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (_) => const AleraConfirmDialog(
        title: 'Discard pending launch?',
        message: 'The Host may already have started the agent. Refresh and check its terminals before starting another. This only discards the retry request.',
        confirmLabel: 'Discard',
        destructive: true,
      ),
    );
    if (mounted && confirmed == true && !_mutating) {
      setState(() => _pendingLaunch = null);
    }
  }

  Future<void> _showContext(MobileAgentDashboardEntry entry) async {
    await Navigator.of(context).push(
      MaterialPageRoute<void>(
        builder: (_) => MobileAgentContextScreen(
          hostId: widget.hostId,
          title: entry.agentName,
          workspaceName: '${entry.projectName} / ${entry.workspace.name}',
          owner: entry.presence.contextOwner,
          initialPresence: entry.presence,
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final provider = workspaceListControllerProvider(widget.hostId);
    final snapshot = ref.watch(provider);
    final data = snapshot.value;
    final clientState = ref.watch(workspaceClientProvider(widget.hostId));
    final client = clientState is AsyncData && !clientState.isLoading
        ? clientState.value
        : null;
    final sameSource =
        data != null && client != null && identical(data.source, client);
    final showList = sameSource && !snapshot.hasError;
    final verified = showList && snapshot is AsyncData && !snapshot.isLoading;
    if (!showList) {
      _indexedSnapshot = null;
      _dashboardIndex = null;
    }
    final terminal = ref
        .watch(terminalClientProvider(widget.hostId))
        .asData
        ?.value;
    final canInterrupt =
        terminal is MobileVerifiedAgentInterruptClient &&
        (terminal as MobileVerifiedAgentInterruptClient)
            .supportsVerifiedAgentInterrupt;
    final canLaunch =
        client?.supportsWorkspaceMutations == true &&
        client?.supportsIdempotentAgentProfileLaunch == true &&
        verified &&
        data.workspaces.any(
          (workspace) => !workspace.isArchived && workspace.status == 'active',
        );
    Future<void> refresh() async {
      try {
        ref.invalidate(provider);
        await ref.read(provider.future);
      } on Object catch (error, stackTrace) {
        _logger.warning('Could not refresh dashboard.', error, stackTrace);
      }
    }

    return Scaffold(
      appBar: AppBar(
        title: const Text('Agent Dashboard'),
        actions: [
          if (client is MobileAgentHistoryClient &&
              (client as MobileAgentHistoryClient).supportsAgentHistory)
            IconButton(
              tooltip: 'Agent History',
              icon: const Icon(Icons.history),
              onPressed: _mutating
                  ? null
                  : () => Navigator.of(context).push(
                      MaterialPageRoute<void>(
                        builder: (_) =>
                            MobileAgentHistoryScreen(hostId: widget.hostId),
                      ),
                    ),
            ),
          IconButton(
            tooltip: 'Find Existing Tab',
            onPressed: _mutating
                ? null
                : widget.onFindExistingTab ??
                      () => Navigator.of(context).push(
                        MaterialPageRoute<void>(
                          builder: (_) =>
                              MobileExistingTabsScreen(hostId: widget.hostId),
                        ),
                      ),
            icon: const Icon(Icons.search),
          ),
          IconButton(
            tooltip: 'New Agent',
            onPressed: canLaunch && !_mutating && _pendingLaunch == null
                ? () => _launchAgent(data)
                : null,
            icon: const Icon(Icons.add),
          ),
          IconButton(
            tooltip: 'Refresh agents',
            onPressed: snapshot.isLoading ? null : refresh,
            icon: const Icon(AleraIcons.refresh),
          ),
        ],
      ),
      body: SafeArea(
        child: Column(
          children: [
            if (_mutating) const LinearProgressIndicator(),
            if (_pendingLaunch != null)
              MaterialBanner(
                content: const Text(
                  'Launch not yet confirmed. Retry the same request or discard it after checking the Host.',
                ),
                actions: [
                  TextButton(
                    onPressed: _mutating || !canLaunch
                        ? null
                        : () => _launchAgent(data),
                    child: const Text('Retry'),
                  ),
                  TextButton(
                    onPressed: _mutating ? null : _discardPendingLaunch,
                    child: const Text('Discard'),
                  ),
                ],
              ),
            Padding(
              padding: const EdgeInsets.all(AleraTokens.space12),
              child: AleraSearchField(
                controller: _query,
                hintText: 'Search agents, projects, workspaces',
                dense: true,
              ),
            ),
            Expanded(
              child: snapshot.hasError
                  ? AleraEmptyState(
                      title: 'Dashboard unavailable',
                      message: snapshot.error.toString(),
                      icon: AleraIcons.cloudOff,
                      action: FilledButton(
                        onPressed: refresh,
                        child: const Text('Retry'),
                      ),
                    )
                  : showList
                  ? ValueListenableBuilder(
                      valueListenable: _query,
                      builder: (context, text, _) {
                        final groups = _groups(data, text.text);
                        final rows = <Object>[
                          for (final group in groups) ...[
                            group,
                            ...group.entries,
                          ],
                        ];
                        final keys = {
                          for (var i = 0; i < rows.length; i++)
                            _dashboardRowKey(rows[i]): i,
                        };
                        final viewKey = Object.hashAll(
                          MobileSearchIndex.terms(text.text),
                        ).toString();
                        return MobileListViewport(
                          key: ValueKey((widget.hostId, client, viewKey)),
                          scope: (widget.hostId, MobileListKind.agents),
                          source: client,
                          viewKey: viewKey,
                          verified: verified,
                          labels: rows.length > MobileListVisitCache.maxLabels
                              ? null
                              : [
                                  for (final row in rows)
                                    switch (row) {
                                      MobileAgentDashboardGroup group =>
                                        MobileListLabel(
                                          title: _groupLabel(group.kind),
                                          header: true,
                                        ),
                                      MobileAgentDashboardEntry entry =>
                                        MobileListLabel(
                                          title:
                                              '${entry.agentName} · ${entry.workspace.name}',
                                        ),
                                      _ => const MobileListLabel(title: ''),
                                    },
                                ],
                          builder: (scroll) => Column(
                            children: [
                              if (!verified)
                                const LinearProgressIndicator(minHeight: 2),
                              Expanded(
                                child: RefreshIndicator(
                                  onRefresh: refresh,
                                  child: ListView.builder(
                                    controller: scroll,
                                    findChildIndexCallback: (key) =>
                                        key is ValueKey
                                        ? keys[key.value]
                                        : null,
                                    physics:
                                        const AlwaysScrollableScrollPhysics(),
                                    itemCount: rows.isEmpty ? 1 : rows.length,
                                    itemBuilder: (context, index) {
                                      if (rows.isEmpty) {
                                        return AleraEmptyState(
                                          title: text.text.trim().isEmpty
                                              ? 'No running agents'
                                              : 'No matching agents',
                                          message: text.text.trim().isEmpty
                                              ? 'Open an agent terminal on the host.'
                                              : 'Try another search.',
                                        );
                                      }
                                      return switch (rows[index]) {
                                        MobileAgentDashboardGroup group =>
                                          Padding(
                                            key: ValueKey(
                                              _dashboardRowKey(group),
                                            ),
                                            padding: const EdgeInsets.fromLTRB(
                                              AleraTokens.space12,
                                              AleraTokens.space16,
                                              AleraTokens.space12,
                                              AleraTokens.space4,
                                            ),
                                            child: Text(
                                              '${_groupLabel(group.kind)} · ${group.entries.length}',
                                              style: Theme.of(context)
                                                  .textTheme
                                                  .titleSmall,
                                            ),
                                          ),
                                        MobileAgentDashboardEntry entry =>
                                          IgnorePointer(
                                            key: ValueKey(
                                              _dashboardRowKey(entry),
                                            ),
                                            ignoring: !verified,
                                            child: ExcludeFocus(
                                              excluding: !verified,
                                              child: _AgentDashboardTile(
                                                entry: entry,
                                                onTap: () => _openAgent(entry),
                                                onContext: () =>
                                                    _showContext(entry),
                                                onInterrupt:
                                                    canInterrupt &&
                                                        entry
                                                            .presence
                                                            .canInterrupt &&
                                                        !_mutating
                                                    ? () =>
                                                          _interruptAgent(entry)
                                                    : null,
                                                onClose:
                                                    verified &&
                                                        data.supportsMutations &&
                                                        !_mutating
                                                    ? () => _closeAgent(entry)
                                                    : null,
                                              ),
                                            ),
                                          ),
                                        _ => const SizedBox.shrink(),
                                      };
                                    },
                                  ),
                                ),
                              ),
                            ],
                          ),
                        );
                      },
                    )
                  : ValueListenableBuilder(
                      valueListenable: _query,
                      builder: (context, text, _) => MobileCachedListPreview(
                        scope: (widget.hostId, MobileListKind.agents),
                        source: client,
                        viewKey: Object.hashAll(
                          MobileSearchIndex.terms(text.text),
                        ).toString(),
                        fallback: const Center(
                          child: CircularProgressIndicator(),
                        ),
                      ),
                    ),
            ),
          ],
        ),
      ),
    );
  }
}

Object _dashboardRowKey(Object row) => switch (row) {
  MobileAgentDashboardGroup group => ('group', group.kind),
  MobileAgentDashboardEntry entry => (
    'agent',
    entry.presence.terminalSessionId,
  ),
  _ => row,
};

String _groupLabel(WorkspaceAgentGroupKind kind) => switch (kind) {
  .waiting => 'Waiting for input',
  .blocked => 'Blocked',
  .interrupted => 'Interrupted',
  .working => 'Working',
  .done => 'Done',
};

class const _AgentDashboardTile({
  required final MobileAgentDashboardEntry entry,
  required final VoidCallback onTap,
  required final VoidCallback onContext,
  final VoidCallback? onClose,
  final VoidCallback? onInterrupt,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final presence = entry.presence;
    final summary = presence.prompt.trim().isNotEmpty
        ? presence.prompt
        : presence.lastAssistantMessage ?? '';
    return Card(
      margin: const EdgeInsets.symmetric(
        horizontal: AleraTokens.space12,
        vertical: AleraTokens.space4,
      ),
      child: ListTile(
        onTap: onTap,
        leading: AgentIdentityIcon(
          agentType: presence.agentType,
          size: AleraTokens.space24,
        ),
        title: Row(
          children: [
            Expanded(
              child: Text(entry.agentName, maxLines: 1, overflow: .ellipsis),
            ),
            AgentRunStateIndicator(status: presence),
          ],
        ),
        subtitle: Column(
          crossAxisAlignment: .start,
          children: [
            Text(
              '${entry.projectName} / ${entry.workspace.name}',
              maxLines: 1,
              overflow: .ellipsis,
            ),
            if (summary.trim().isNotEmpty)
              Text(
                summary,
                maxLines: 2,
                overflow: .ellipsis,
                style: Theme.of(context).textTheme.bodySmall,
              ),
          ],
        ),
        trailing: PopupMenuButton<String>(
          tooltip: 'Agent actions',
          onSelected: (action) {
            switch (action) {
              case 'open':
                onTap();
              case 'context':
                onContext();
              case 'interrupt':
                onInterrupt?.call();
              case 'close':
                onClose?.call();
            }
          },
          itemBuilder: (_) => [
            const PopupMenuItem(value: 'open', child: Text('Open Terminal')),
            const PopupMenuItem(value: 'context', child: Text('View Context')),
            if (onInterrupt != null)
              const PopupMenuItem(
                value: 'interrupt',
                child: Text('Interrupt Agent'),
              ),
            PopupMenuItem(
              value: 'close',
              enabled: onClose != null,
              child: const Text('Close Terminal'),
            ),
          ],
        ),
      ),
    );
  }
}
