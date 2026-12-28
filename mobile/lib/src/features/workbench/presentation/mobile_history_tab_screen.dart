import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/feedback/alera_empty_state.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:alera_mobile/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_history.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_existing_tabs.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_existing_tabs_provider.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/host_section_activity.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_existing_tab_row.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

/// The one Tab in which a conversation of the history was verified to be.
/// Opening it is a step of its own, because it may resume the Agent.
class const MobileHistoryTabScreen({
  super.key,
  required final String hostId,
  required final MobileHistoryLocation location,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<MobileHistoryTabScreen> createState() =>
      _MobileHistoryTabScreenState();
}

class _MobileHistoryTabScreenState
    extends ConsumerState<MobileHistoryTabScreen> {
  static final _logger = Logger('MobileHistoryTabScreen');
  bool _opening = false;

  bool _isLocated(MobileExistingTabEntry entry) {
    final located = widget.location;
    return located.found &&
        entry.workspace.id == located.source.workspaceId &&
        entry.tab.id == located.tabId &&
        entry.tab.terminalSessionId == located.sessionId &&
        entry.tab.contextOwner?.conversationId == located.conversationId;
  }

  Future<void> _open(MobileExistingTabEntry entry) async {
    if (_opening) return;
    _opening = true;
    final located = widget.location;
    final messenger = ScaffoldMessenger.of(context);
    try {
      final approved = await showDialog<bool>(
        context: context,
        builder: (dialogContext) => AleraConfirmDialog(
          title: mobileText(dialogContext, 'Open verified saved Tab'),
          message: mobileText(
            dialogContext,
            'Opening the terminal may resume its stopped provider process. Continue only if you want to open the original saved Tab.',
          ),
          confirmLabel: mobileText(dialogContext, 'Open Tab'),
          cancelLabel: mobileText(dialogContext, 'Cancel'),
        ),
      );
      if (!mounted || approved != true) return;
      final historyClient = await ref.read(
        workspaceClientProvider(widget.hostId).future,
      );
      if (historyClient is! MobileAgentHistoryRecoveryClient) {
        throw StateError('History recovery unavailable.');
      }
      final current = await (historyClient as MobileAgentHistoryRecoveryClient)
          .locateAgentHistory(located.source);
      if (!current.found ||
          current.tabId != located.tabId ||
          current.sessionId != located.sessionId ||
          current.conversationId != located.conversationId) {
        throw StateError(
          'The verified historical Tab changed. Locate it again.',
        );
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
      if (tab.id != located.tabId ||
          tab.terminalSessionId != located.sessionId ||
          tab.contextOwner?.conversationId != located.conversationId) {
        throw StateError('The verified Agent activation changed.');
      }
      await Navigator.of(context).push(
        MaterialPageRoute<void>(
          builder: (_) => WorkspaceTabsScreen(
            hostId: widget.hostId,
            workspace: entry.workspace,
            initialTabId: tab.id,
            initialTerminalSessionId: tab.terminalSessionId,
            initialAgentConversationId: located.conversationId,
            selectFallbackTab: false,
          ),
        ),
      );
      if (mounted) ref.invalidate(mobileExistingTabsProvider(widget.hostId));
    } on Object catch (error, stackTrace) {
      _logger.warning('Could not open historical terminal.', error, stackTrace);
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

  Future<void> _refresh() async {
    final provider = mobileExistingTabsProvider(widget.hostId);
    try {
      ref.invalidate(provider);
      await ref.read(provider.future);
    } on Object catch (error, stackTrace) {
      _logger.warning('Could not refresh existing tabs.', error, stackTrace);
    }
  }

  @override
  Widget build(BuildContext context) {
    final catalog = ref.watch(mobileExistingTabsProvider(widget.hostId));
    final verified =
        catalog is AsyncData &&
        !catalog.isLoading &&
        catalog.value?.refreshing == false;
    final entry = verified
        ? catalog.value!.entries.where(_isLocated).firstOrNull
        : null;
    return Scaffold(
      appBar: AppBar(
        title: const MobileText('Find Existing Tab'),
        actions: [
          IconButton(
            tooltip: mobileText(context, 'Refresh terminals'),
            onPressed: verified || catalog.hasError ? _refresh : null,
            icon: const Icon(AleraIcons.refresh),
          ),
        ],
      ),
      body: SafeArea(
        child: Column(
          children: [
            const Padding(
              padding: EdgeInsets.all(AleraTokens.space12),
              child: MobileText(
                'Showing only the verified historical Tab. Opening is a separate action.',
              ),
            ),
            Expanded(
              child: catalog.hasError
                  ? AleraEmptyState(
                      title: mobileText(context, 'Could not load terminals'),
                      message: mobileText(
                        context,
                        'Check the host connection and retry.',
                      ),
                      action: FilledButton(
                        onPressed: _refresh,
                        child: const MobileText('Retry'),
                      ),
                    )
                  : !verified
                  ? const Center(child: CircularProgressIndicator())
                  : RefreshIndicator(
                      onRefresh: _refresh,
                      child: ListView(
                        physics: const AlwaysScrollableScrollPhysics(),
                        children: [
                          if (entry == null)
                            AleraEmptyState(
                              title: mobileText(
                                context,
                                'No matching terminals',
                              ),
                              message: mobileText(
                                context,
                                'Search registered tabs only. Private provider history is not included.',
                              ),
                            )
                          else
                            MobileExistingTabRow(
                              entry: entry,
                              onOpen: () => _open(entry),
                            ),
                        ],
                      ),
                    ),
            ),
          ],
        ),
      ),
    );
  }
}
