import 'dart:async';
import 'dart:math';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/feedback/alera_empty_state.dart';
import 'package:alera_mobile/src/design_system/forms/alera_search_field.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:alera_mobile/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_agent_link.dart';
import 'package:alera_mobile/src/features/runtime/domain/agent_profile_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_history.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/terminal/application/mobile_pending_agent_opens.dart';
import 'package:alera_mobile/src/features/terminal/application/tabs_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/application/workspace_tab_visit_cache.dart';
import 'package:alera_mobile/src/features/terminal/presentation/cross_project_tabs_screen.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_existing_tabs.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_existing_tabs_provider.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_list_visit_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_search_index.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:alera_mobile/src/features/workbench/presentation/agent_identity_icon.dart';
import 'package:alera_mobile/src/features/workbench/presentation/agent_run_state_indicator.dart';
import 'package:alera_mobile/src/features/workbench/presentation/host_section_activity.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_existing_tabs_agent_dialog.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_list_visit_view.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

part 'mobile_existing_tabs_actions.dart';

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
  bool _mutating = false;
  bool _choosingAgent = false;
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
      if (oldWidget.hostId != widget.hostId) {
        _mutating = false;
        _choosingAgent = false;
      }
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
    if (_opening || _mutating) return;
    _opening = true;
    final messenger = ScaffoldMessenger.of(context);
    try {
      final located = widget.historyLocation;
      if (located != null) {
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
      if (located != null) {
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
        if (mounted) {
          ref.invalidate(mobileExistingTabsProvider(widget.hostId));
        }
      } else {
        final currentEntries =
            ref
                .read(mobileExistingTabsProvider(widget.hostId))
                .value
                ?.entries ??
            const <MobileExistingTabEntry>[];
        final verifiedEntry = MobileExistingTabEntry(
          workspace: entry.workspace,
          tab: tab,
          projectName: entry.projectName,
          agent: entry.agent,
          activityAt: entry.activityAt,
        );
        final initialEntries = <MobileExistingTabEntry>[
          for (final item in currentEntries)
            if (item.tab.id == tab.id) verifiedEntry else item,
          if (!currentEntries.any((item) => item.tab.id == tab.id))
            verifiedEntry,
        ];
        final visited = <String>{entry.workspace.id};
        await Navigator.of(context).push(
          MaterialPageRoute<void>(
            builder: (_) => CrossProjectTabsScreen(
              hostId: widget.hostId,
              initialEntries: initialEntries,
              initialTabId: tab.id,
              initialTerminalSessionId: tab.terminalSessionId,
              onWorkspaceVisited: visited.add,
            ),
          ),
        );
        if (mounted) {
          unawaited(
            ref
                .read(mobileExistingTabsProvider(widget.hostId).notifier)
                .refreshChanges(visitedWorkspaceIds: visited),
          );
        }
      }
    } on Object catch (error, stackTrace) {
      _logger.warning('Could not open existing terminal.', error, stackTrace);
      if (messenger.mounted) {
        messenger.showSnackBar(
          SnackBar(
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
    final canOpenAgent =
        !historical &&
        workspaceSource is MobileAgentTerminalClient &&
        (workspaceSource as MobileAgentTerminalClient).supportsAgentTerminals;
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
        title: const MobileText('Find Existing Tab'),
        actions: [
          if (!historical)
            IconButton(
              key: const ValueKey('existing-tabs-new-agent'),
              tooltip: mobileText(context, 'New Agent'),
              onPressed: canOpenAgent && !_opening && !_mutating
                  ? () => unawaited(_newAgent())
                  : null,
              icon: const Icon(Icons.add),
            ),
          IconButton(
            tooltip: mobileText(context, 'Refresh terminals'),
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
            if (_mutating) const LinearProgressIndicator(minHeight: 2),
            if (widget.historyLocation != null)
              const Padding(
                padding: EdgeInsets.all(AleraTokens.space12),
                child: MobileText(
                  'Showing only the verified historical Tab. Opening is a separate action.',
                ),
              ),
            if (widget.historyLocation == null)
              Padding(
                padding: const EdgeInsets.all(AleraTokens.space12),
                child: AleraSearchField(
                  controller: _query,
                  hintText: mobileText(
                    context,
                    'Search title, agent, project, workspace',
                  ),
                  dense: true,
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
                        onPressed: refresh,
                        child: const MobileText('Retry'),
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
                                mobileText(
                                  context,
                                  '{count} terminals · {workspaces} workspaces checked',
                                  {
                                    'count': matches.length,
                                    'workspaces': value.scannedWorkspaces,
                                  },
                                ),
                                style: Theme.of(context).textTheme.bodySmall,
                              ),
                            ),
                            if (failed > 0)
                              Padding(
                                padding: const EdgeInsets.symmetric(
                                  horizontal: AleraTokens.space12,
                                ),
                                child: Text(
                                  mobileText(
                                    context,
                                    '{count} workspaces could not be checked. Pull to refresh.',
                                    {'count': failed},
                                  ),
                                  style: Theme.of(context).textTheme.bodySmall
                                      ?.copyWith(color: AleraTokens.warning),
                                ),
                              ),
                            Expanded(
                              child: Stack(
                                children: <Widget>[
                                  MobileListViewport(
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
                                              title: mobileText(
                                                context,
                                                'No matching terminals',
                                              ),
                                              message: mobileText(
                                                context,
                                                'Search registered tabs only. Private provider history is not included.',
                                              ),
                                            );
                                          }
                                          final entry = matches[index];
                                          final agent = entry.agent;
                                          final canAct =
                                              (historical
                                                  ? verified
                                                  : sameSources &&
                                                        catalog is AsyncData &&
                                                        !catalog.isLoading) &&
                                              !_opening &&
                                              !_mutating;
                                          return GestureDetector(
                                            key: ValueKey(entry.tab.id),
                                            onSecondaryTap:
                                                !historical && canAct
                                                ? () => unawaited(
                                                    _showEntryActions(
                                                      entry,
                                                      canOpenAgent:
                                                          canOpenAgent,
                                                    ),
                                                  )
                                                : null,
                                            child: ListTile(
                                              leading: agent == null
                                                  ? const Icon(Icons.terminal)
                                                  : AgentIdentityIcon(
                                                      agentType:
                                                          agent.agentType,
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
                                              trailing: Row(
                                                mainAxisSize: .min,
                                                children: <Widget>[
                                                  if (agent != null)
                                                    AgentRunStateIndicator(
                                                      status: agent,
                                                    ),
                                                  if (!historical)
                                                    IconButton(
                                                      key: ValueKey(
                                                        'existing-tab-close-${entry.tab.id}',
                                                      ),
                                                      tooltip: mobileText(
                                                        context,
                                                        'Close Tab',
                                                      ),
                                                      icon: const Icon(
                                                        Icons.close,
                                                        size:
                                                            AleraTokens.space20,
                                                      ),
                                                      onPressed: canAct
                                                          ? () => unawaited(
                                                              _closeTab(entry),
                                                            )
                                                          : null,
                                                    )
                                                  else if (agent == null)
                                                    const Icon(
                                                      AleraIcons.chevronRight,
                                                    ),
                                                ],
                                              ),
                                              onTap: canAct
                                                  ? () => _open(entry)
                                                  : null,
                                              onLongPress: !historical && canAct
                                                  ? () => unawaited(
                                                      _showEntryActions(
                                                        entry,
                                                        canOpenAgent:
                                                            canOpenAgent,
                                                      ),
                                                    )
                                                  : null,
                                            ),
                                          );
                                        },
                                      ),
                                    ),
                                  ),
                                  if (!verified)
                                    const Positioned(
                                      top: 0,
                                      left: 0,
                                      right: 0,
                                      child: LinearProgressIndicator(
                                        minHeight: AleraTokens.strokeSm,
                                      ),
                                    ),
                                ],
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
