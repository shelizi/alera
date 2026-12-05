import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/feedback/alera_empty_state.dart';
import 'package:alera_mobile/src/design_system/forms/alera_search_field.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:alera_mobile/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_history.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_existing_tabs.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_existing_tabs_provider.dart';
import 'package:alera_mobile/src/features/workbench/presentation/agent_identity_icon.dart';
import 'package:alera_mobile/src/features/workbench/presentation/agent_run_state_indicator.dart';
import 'package:alera_mobile/src/features/workbench/presentation/host_section_activity.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

class const MobileExistingTabsScreen({
  super.key,
  required final String hostId,
  final MobileHistoryLocation? historyLocation,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<MobileExistingTabsScreen> createState() =>
      _MobileExistingTabsScreenState();
}

class _MobileExistingTabsScreenState
    extends ConsumerState<MobileExistingTabsScreen> {
  static final _logger = Logger('MobileExistingTabsScreen');
  final _query = TextEditingController();
  bool _opening = false;

  @override
  void dispose() {
    _query.dispose();
    super.dispose();
  }

  Future<void> _open(MobileExistingTabEntry entry) async {
    if (_opening) return;
    _opening = true;
    final messenger = ScaffoldMessenger.of(context);
    try {
      final located = widget.historyLocation;
      if (located != null) {
        final approved = await showDialog<bool>(
          context: context,
          builder: (_) => const AleraConfirmDialog(
            title: 'Open verified saved Tab',
            message: 'Opening the terminal may resume its stopped provider process. Continue only if you want to open the original saved Tab.',
            confirmLabel: 'Open Tab',
          ),
        );
        if (!mounted || approved != true) return;
        final historyClient = await ref.read(
          workspaceClientProvider(widget.hostId).future,
        );
        if (historyClient is! MobileAgentHistoryRecoveryClient) {
          throw StateError('History recovery unavailable.');
        }
        final current =
            await (historyClient as MobileAgentHistoryRecoveryClient)
                .locateAgentHistory(located.source);
        if (!current.found ||
            current.tabId != located.tabId ||
            current.sessionId != located.sessionId ||
            current.conversationId != located.conversationId) {
          throw StateError(
            'The verified historical Tab changed. Locate it again.',
          );
        }
      }
      final client = await ref.read(
        terminalClientProvider(widget.hostId).future,
      );
      if (!mounted) return;
      final tab = requireExistingTab(
        await client.listTabs(entry.workspace.id),
        entry,
      );
      if (!mounted || !HostSectionActivity.canNavigate(context)) return;
      if (located != null &&
          (tab.id != located.tabId ||
              tab.terminalSessionId != located.sessionId ||
              tab.contextOwner?.conversationId != located.conversationId)) {
        throw StateError('The verified Agent activation changed.');
      }
      await Navigator.of(context).push(
        MaterialPageRoute<void>(
          builder: (_) => WorkspaceTabsScreen(
            hostId: widget.hostId,
            workspace: entry.workspace,
            initialTabId: tab.id,
            initialTerminalSessionId: tab.terminalSessionId,
            initialAgentConversationId: located?.conversationId,
            selectFallbackTab: false,
          ),
        ),
      );
      if (mounted) ref.invalidate(mobileExistingTabsProvider(widget.hostId));
    } on Object catch (error, stackTrace) {
      _logger.warning('Could not open existing terminal.', error, stackTrace);
      if (messenger.mounted) {
        messenger.showSnackBar(
          SnackBar(content: Text('Could not open terminal: $error')),
        );
      }
    } finally {
      _opening = false;
    }
  }

  @override
  Widget build(BuildContext context) {
    final provider = mobileExistingTabsProvider(widget.hostId);
    final catalog = ref.watch(provider);
    Future<void> refresh() async {
      try {
        ref.invalidate(provider);
        await ref.read(provider.future);
      } on Object catch (error, stackTrace) {
        _logger.warning('Could not refresh existing tabs.', error, stackTrace);
      }
    }

    return Scaffold(
      appBar: AppBar(
        title: const Text('Find Existing Tab'),
        actions: [
          IconButton(
            tooltip: 'Refresh terminals',
            onPressed: catalog.isLoading ? null : refresh,
            icon: const Icon(AleraIcons.refresh),
          ),
        ],
      ),
      body: SafeArea(
        child: Column(
          children: [
            if (widget.historyLocation != null)
              const Padding(
                padding: EdgeInsets.all(AleraTokens.space12),
                child: Text(
                  'Showing only the verified historical Tab. Opening is a separate action.',
                ),
              ),
            if (widget.historyLocation == null)
              Padding(
                padding: const EdgeInsets.all(AleraTokens.space12),
                child: AleraSearchField(
                  controller: _query,
                  hintText: 'Search title, agent, project, workspace',
                  dense: true,
                ),
              ),
            Expanded(
              child: switch (catalog) {
                AsyncError(:final error) => AleraEmptyState(
                  title: 'Could not load terminals',
                  message: error.toString(),
                  action: FilledButton(
                    onPressed: refresh,
                    child: const Text('Retry'),
                  ),
                ),
                AsyncData(:final value) => ValueListenableBuilder(
                  valueListenable: _query,
                  builder: (context, text, _) {
                    final located = widget.historyLocation;
                    final matches = value.entries
                        .where(
                          (entry) => located == null
                              ? entry.matches(text.text)
                              : located.found &&
                                    entry.workspace.id ==
                                        located.source.workspaceId &&
                                    entry.tab.id == located.tabId &&
                                    entry.tab.terminalSessionId ==
                                        located.sessionId &&
                                    entry.tab.contextOwner?.conversationId ==
                                        located.conversationId,
                        )
                        .toList(growable: false);
                    final failed = value.unavailableWorkspaces.length;
                    return Column(
                      crossAxisAlignment: .stretch,
                      children: [
                        Padding(
                          padding: const EdgeInsets.symmetric(
                            horizontal: AleraTokens.space12,
                            vertical: AleraTokens.space4,
                          ),
                          child: Text(
                            '${matches.length} terminals · ${value.scannedWorkspaces} workspaces checked',
                            style: Theme.of(context).textTheme.bodySmall,
                          ),
                        ),
                        if (failed > 0)
                          Padding(
                            padding: const EdgeInsets.symmetric(
                              horizontal: AleraTokens.space12,
                            ),
                            child: Text(
                              '$failed workspaces could not be checked. Pull to refresh.',
                              style: Theme.of(context).textTheme.bodySmall
                                  ?.copyWith(color: AleraTokens.warning),
                            ),
                          ),
                        Expanded(
                          child: RefreshIndicator(
                            onRefresh: refresh,
                            child: ListView.builder(
                              physics: const AlwaysScrollableScrollPhysics(),
                              itemCount: matches.isEmpty ? 1 : matches.length,
                              itemBuilder: (context, index) {
                                if (matches.isEmpty) {
                                  return AleraEmptyState(
                                    title: 'No matching terminals',
                                    message: 'Search existing registered tabs, not private provider history.',
                                  );
                                }
                                final entry = matches[index];
                                final agent = entry.agent;
                                return ListTile(
                                  key: ValueKey(entry.tab.id),
                                  leading: agent == null
                                      ? const Icon(Icons.terminal)
                                      : AgentIdentityIcon(
                                          agentType: agent.agentType,
                                          size: AleraTokens.space24,
                                        ),
                                  title: Text(
                                    entry.tab.displayTitle,
                                    maxLines: 1,
                                    overflow: .ellipsis,
                                  ),
                                  subtitle: Text(
                                    '${entry.projectName} / ${entry.workspace.name}',
                                    maxLines: 1,
                                    overflow: .ellipsis,
                                  ),
                                  trailing: agent == null
                                      ? const Icon(AleraIcons.chevronRight)
                                      : AgentRunStateIndicator(status: agent),
                                  onTap: () => _open(entry),
                                );
                              },
                            ),
                          ),
                        ),
                      ],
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
