import 'dart:async';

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
import 'package:alera_mobile/src/features/workbench/application/mobile_search_index.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_list_visit_cache.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_list_visit_view.dart';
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
  bool? _sectionActive;
  List<MobileExistingTabEntry>? _indexedEntries;
  MobileSearchIndex<MobileExistingTabEntry>? _searchIndex;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final active =
        context
            .dependOnInheritedWidgetOfExactType<HostSectionActivity>()
            ?.active ??
        true;
    final returning = _sectionActive == false && active;
    _sectionActive = active;
    if (returning && widget.historyLocation == null) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && HostSectionActivity.canNavigate(context)) {
          unawaited(
            ref
                .read(mobileExistingTabsProvider(widget.hostId).notifier)
                .refreshChanges(),
          );
        }
      });
    }
  }

  @override
  void didUpdateWidget(MobileExistingTabsScreen oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.hostId != widget.hostId ||
        oldWidget.historyLocation != widget.historyLocation) {
      _indexedEntries = null;
      _searchIndex = null;
      _query.clear();
    }
  }

  List<MobileExistingTabEntry> _matches(
    MobileExistingTabsCatalog catalog,
    String query,
  ) {
    if (!identical(_indexedEntries, catalog.entries)) {
      _indexedEntries = catalog.entries;
      _searchIndex = MobileSearchIndex(
        catalog.entries,
        (entry) => entry.searchDocument,
      );
    }
    return _searchIndex!.search(query);
  }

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
      if (mounted) {
        final provider = mobileExistingTabsProvider(widget.hostId);
        if (located != null) {
          ref.invalidate(provider);
        } else {
          await ref
              .read(provider.notifier)
              .refreshChanges(visitedWorkspaceId: entry.workspace.id);
        }
      }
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
    final workspace = ref.watch(workspaceClientProvider(widget.hostId));
    final terminal = ref.watch(terminalClientProvider(widget.hostId));
    final workspaceSource = workspace is AsyncData && !workspace.isLoading
        ? workspace.value
        : null;
    final terminalSource = terminal is AsyncData && !terminal.isLoading
        ? terminal.value
        : null;
    final value = catalog.value;
    final sameSources =
        value != null &&
        workspaceSource != null &&
        terminalSource != null &&
        identical(value.workspaceSource, workspaceSource) &&
        identical(value.terminalSource, terminalSource);
    final verified =
        sameSources &&
        catalog is AsyncData &&
        !catalog.isLoading &&
        !value.refreshing;
    final historical = widget.historyLocation != null;
    final showList =
        sameSources && !catalog.hasError && (!historical || verified);
    final cacheSource =
        !historical && identical(workspaceSource, terminalSource)
        ? terminalSource
        : null;
    if (!showList) {
      _indexedEntries = null;
      _searchIndex = null;
    }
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
            onPressed: catalog.isLoading || value?.refreshing == true
                ? null
                : refresh,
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
              child: catalog.hasError
                  ? AleraEmptyState(
                      title: 'Could not load terminals',
                      message: catalog.error.toString(),
                      action: FilledButton(
                        onPressed: refresh,
                        child: const Text('Retry'),
                      ),
                    )
                  : showList
                  ? ValueListenableBuilder(
                      valueListenable: _query,
                      builder: (context, text, _) {
                        final located = widget.historyLocation;
                        final matches = located == null
                            ? _matches(value, text.text)
                            : value.entries
                                  .where(
                                    (entry) =>
                                        located.found &&
                                        entry.workspace.id ==
                                            located.source.workspaceId &&
                                        entry.tab.id == located.tabId &&
                                        entry.tab.terminalSessionId ==
                                            located.sessionId &&
                                        entry
                                                .tab
                                                .contextOwner
                                                ?.conversationId ==
                                            located.conversationId,
                                  )
                                  .toList(growable: false);
                        final keys = {
                          for (var i = 0; i < matches.length; i++)
                            matches[i].tab.id: i,
                        };
                        final viewKey = Object.hashAll(
                          MobileSearchIndex.terms(text.text),
                        ).toString();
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
                            if (!verified)
                              const LinearProgressIndicator(minHeight: 2),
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
                              child: MobileListViewport(
                                key: ValueKey((
                                  widget.hostId,
                                  workspaceSource,
                                  terminalSource,
                                  historical,
                                  viewKey,
                                )),
                                scope: (
                                  widget.hostId,
                                  MobileListKind.terminals,
                                ),
                                source: cacheSource,
                                viewKey: viewKey,
                                verified: verified && !historical,
                                labels:
                                    matches.length >
                                        MobileListVisitCache.maxLabels
                                    ? null
                                    : [
                                        for (final entry in matches)
                                          MobileListLabel(
                                            title: entry.tab.displayTitle,
                                          ),
                                      ],
                                builder: (scroll) => RefreshIndicator(
                                  onRefresh: refresh,
                                  child: ListView.builder(
                                    controller: scroll,
                                    findChildIndexCallback: (key) =>
                                        key is ValueKey
                                        ? keys[key.value]
                                        : null,
                                    physics:
                                        const AlwaysScrollableScrollPhysics(),
                                    itemCount: matches.isEmpty
                                        ? 1
                                        : matches.length,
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
                                            ? const Icon(
                                                AleraIcons.chevronRight,
                                              )
                                            : AgentRunStateIndicator(
                                                status: agent,
                                              ),
                                        onTap: verified
                                            ? () => _open(entry)
                                            : null,
                                      );
                                    },
                                  ),
                                ),
                              ),
                            ),
                          ],
                        );
                      },
                    )
                  : ValueListenableBuilder(
                      valueListenable: _query,
                      builder: (context, text, _) => MobileCachedListPreview(
                        scope: (widget.hostId, MobileListKind.terminals),
                        source: cacheSource,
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
