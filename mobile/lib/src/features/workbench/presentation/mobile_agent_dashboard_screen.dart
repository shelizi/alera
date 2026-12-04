import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/feedback/alera_empty_state.dart';
import 'package:alera_mobile/src/design_system/forms/alera_search_field.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_dashboard.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_agent_run_groups.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:alera_mobile/src/features/workbench/presentation/agent_identity_icon.dart';
import 'package:alera_mobile/src/features/workbench/presentation/agent_run_state_indicator.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

/// Live cross-project Agent overview for one paired Host.
class const MobileAgentDashboardScreen({
  super.key,
  required final String hostId,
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

  @override
  void dispose() {
    _query.dispose();
    super.dispose();
  }

  Future<void> _openAgent(MobileAgentDashboardEntry entry) async {
    if (_opening) return;
    _opening = true;
    final messenger = ScaffoldMessenger.of(context);
    try {
      final client = await ref.read(
        terminalClientProvider(widget.hostId).future,
      );
      final tabs = await client.listTabs(entry.workspace.id);
      final status = entry.presence;
      final matches = tabs.where(
        (tab) =>
            tab.isTerminal &&
            tab.id == status.tabId &&
            tab.workspaceId == status.workspaceId &&
            tab.terminalSessionId == status.terminalSessionId,
      );
      if (matches.length != 1) {
        throw StateError('Agent terminal changed. Refresh the dashboard.');
      }
      if (!mounted) return;
      await Navigator.of(context).push(
        MaterialPageRoute<void>(
          builder: (_) => WorkspaceTabsScreen(
            hostId: widget.hostId,
            workspace: entry.workspace,
            initialTabId: status.tabId,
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

  @override
  Widget build(BuildContext context) {
    final provider = workspaceListControllerProvider(widget.hostId);
    final snapshot = ref.watch(provider);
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
          IconButton(
            tooltip: 'Refresh agents',
            onPressed: refresh,
            icon: const Icon(AleraIcons.refresh),
          ),
        ],
      ),
      body: SafeArea(
        child: Column(
          children: [
            Padding(
              padding: const EdgeInsets.all(AleraTokens.space12),
              child: AleraSearchField(
                controller: _query,
                hintText: 'Search agents, projects, workspaces',
                dense: true,
              ),
            ),
            Expanded(
              child: switch (snapshot) {
                AsyncError(:final error) => AleraEmptyState(
                  title: 'Dashboard unavailable',
                  message: error.toString(),
                  icon: AleraIcons.cloudOff,
                  action: FilledButton(
                    onPressed: refresh,
                    child: const Text('Retry'),
                  ),
                ),
                AsyncData(:final value) => ValueListenableBuilder(
                  valueListenable: _query,
                  builder: (context, text, _) {
                    final groups = buildMobileAgentDashboard(
                      workspaces: value.workspaces,
                      projects: value.projects,
                      presence: value.agentPresence,
                      query: text.text,
                    );
                    final rows = <Object>[
                      for (final group in groups) ...[group, ...group.entries],
                    ];
                    return RefreshIndicator(
                      onRefresh: refresh,
                      child: ListView.builder(
                        physics: const AlwaysScrollableScrollPhysics(),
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
                            MobileAgentDashboardGroup group => Padding(
                              padding: const EdgeInsets.fromLTRB(
                                AleraTokens.space12,
                                AleraTokens.space16,
                                AleraTokens.space12,
                                AleraTokens.space4,
                              ),
                              child: Text(
                                '${_groupLabel(group.kind)} · ${group.entries.length}',
                                style: Theme.of(context).textTheme.titleSmall,
                              ),
                            ),
                            MobileAgentDashboardEntry entry =>
                              _AgentDashboardTile(
                                key: ValueKey(entry.presence.terminalSessionId),
                                entry: entry,
                                onTap: () => _openAgent(entry),
                              ),
                            _ => const SizedBox.shrink(),
                          };
                        },
                      ),
                    );
                  },
                ),
                _ => const Center(child: CircularProgressIndicator()),
              },
            ),
          ],
        ),
      ),
    );
  }
}

String _groupLabel(WorkspaceAgentGroupKind kind) => switch (kind) {
  .waiting => 'Waiting for input',
  .blocked => 'Blocked',
  .interrupted => 'Interrupted',
  .working => 'Working',
  .done => 'Done',
};

class const _AgentDashboardTile({
  super.key,
  required final MobileAgentDashboardEntry entry,
  required final VoidCallback onTap,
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
        trailing: const Icon(AleraIcons.chevronRight),
      ),
    );
  }
}
