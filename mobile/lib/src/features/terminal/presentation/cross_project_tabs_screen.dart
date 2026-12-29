import 'dart:async';
import 'dart:math';

import 'package:alera_mobile/src/app/horizontal_navigation_edges.dart';
import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_rename_dialog.dart';
import 'package:alera_mobile/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera_mobile/src/design_system/layout/directional_tab_transition.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_agent_link.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_entrance.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_worker_route.dart';
import 'package:alera_mobile/src/features/quotas/presentation/agent_quotas_panel.dart';
import 'package:alera_mobile/src/features/runtime/domain/agent_profile_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/terminal/application/agent_presence_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/mobile_pending_agent_opens.dart';
import 'package:alera_mobile/src/features/terminal/application/tabs_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_session_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_tab_session.dart';
import 'package:alera_mobile/src/features/terminal/application/workspace_tab_visit_cache.dart';
import 'package:alera_mobile/src/features/terminal/domain/terminal_compose_draft.dart';
import 'package:alera_mobile/src/features/terminal/presentation/cross_project_tab_strip.dart';
import 'package:alera_mobile/src/features/terminal/presentation/mobile_terminal_replay_cache.dart';
import 'package:alera_mobile/src/features/terminal/presentation/mobile_terminal_replay_cache_provider.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_keys_settings_screen.dart';
import 'package:alera_mobile/src/features/terminal/presentation/agent_turn_read_receipt.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_tab_view.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_panel_search.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_side_panel.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tab_swipe_region.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tab_warm_slot.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_existing_tabs.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_existing_tabs_provider.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_context_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_existing_tabs_agent_dialog.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_directory_browser_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_navigation.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_status_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

part 'cross_project_tabs_actions.dart';

typedef _WarmCrossProjectEntry = ({String workspaceId, String sessionId});

/// Cross-project terminal tab switcher opened from the Tabs section.
///
/// Mirrors [WorkspaceTabsScreen]'s warm-slot retention so switching across
/// projects reuses live mounted [TerminalTabView]s without re-attaching or
/// reloading history.
class CrossProjectTabsScreen extends ConsumerStatefulWidget {
  const CrossProjectTabsScreen({
    super.key,
    required this.hostId,
    required this.initialEntries,
    required this.initialTabId,
    required this.initialTerminalSessionId,
    this.onWorkspaceVisited,
  });

  final String hostId;
  final List<MobileExistingTabEntry> initialEntries;
  final String initialTabId;
  final String initialTerminalSessionId;
  final ValueChanged<String>? onWorkspaceVisited;

  @override
  ConsumerState<CrossProjectTabsScreen> createState() =>
      _CrossProjectTabsScreenState();
}

class _CrossProjectTabsScreenState extends ConsumerState<CrossProjectTabsScreen>
    with WidgetsBindingObserver {
  static final Logger _logger = Logger('CrossProjectTabsScreen');
  static const _swipeAttachDelay = Duration(milliseconds: 140);
  // Active tab plus up to 3 recently visited cross-project tabs stay mounted
  // offstage with live parsers. Memory pressure and per-terminal cell budgets
  // evict hidden slots automatically.
  static const _warmTabLimit = 4;

  final _warmTabs = <String, _WarmCrossProjectEntry>{};
  final _drafts = <String, TerminalComposeDraft>{};
  final _tabOrder = <String>[];
  MobileTerminalClient? _warmClient;
  Timer? _swipeAttachTimer;
  String? _pendingSwipeTabId;
  String? _selectedTabId;
  String? _requiredInitialSessionId;
  bool _creating = false;
  bool _closing = false;
  bool _pinning = false;
  bool _showingActions = false;
  bool _panelOpen = false;

  /// The page behind the chat keeps its size, whatever keyboard is open there.
  bool _chatOpen = false;
  final _chatEntranceKey = GlobalKey();
  List<MobileExistingTabEntry> _entries = const [];

  Widget _chatEntrance({required bool bar}) => MobileManagementEntrance(
    key: _chatEntranceKey,
    hostId: widget.hostId,
    bar: bar,
    showWorker: _showWorker,
    openWorkspace: () => _selectedEntry(_entries)?.workspace,
    onOpenChanged: (open) {
      if (mounted) setState(() => _chatOpen = open);
    },
  );

  void _showWorker(MobileWorkerPlace place) {
    if (!mounted || _closing) return;
    final entry = _entries
        .where((entry) => entry.tab.id == place.tab?.id)
        .firstOrNull;
    if (entry == null) {
      unawaited(
        Navigator.of(context)
            .pushReplacement(mobileWorkerRoute(widget.hostId, place)),
      );
    } else if (_selectedEntry(_entries)?.tab.id != entry.tab.id) {
      _select(entry);
    }
  }

  WorkspacePanelPage _panelPage = WorkspacePanelPage.tabs;
  int _panelFileRevision = 0;
  ModalRoute<dynamic>? _edgeRoute;
  late final MobileTerminalReplayCache _replayCache;
  late final WorkspaceTabVisitCache _visits;

  (String, String, String) _cacheKey(String workspaceId, String tabId) =>
      (widget.hostId, workspaceId, tabId);

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _replayCache = ref.read(mobileTerminalReplayCacheProvider);
    _visits = ref.read(workspaceTabVisitCacheProvider);
    _selectedTabId = widget.initialTabId;
    _requiredInitialSessionId = widget.initialTerminalSessionId;
    for (final entry in widget.initialEntries) {
      _tabOrder.add(entry.tab.id);
      if (entry.tab.id == widget.initialTabId) {
        widget.onWorkspaceVisited?.call(entry.workspace.id);
      }
    }
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final route = ModalRoute.of(context);
    if (!identical(route, _edgeRoute)) {
      reserveMobileRightEdge(_edgeRoute, false);
      _edgeRoute = route;
      reserveMobileRightEdge(route, true);
    }
  }

  @override
  void didUpdateWidget(CrossProjectTabsScreen oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.hostId != widget.hostId) {
      _warmTabs.clear();
      _warmClient = null;
      _drafts.clear();
      _tabOrder
        ..clear()
        ..addAll(widget.initialEntries.map((entry) => entry.tab.id));
      _cancelPendingSwipeAttach();
      _selectedTabId = widget.initialTabId;
      _requiredInitialSessionId = widget.initialTerminalSessionId;
      _creating = false;
      _closing = false;
      _pinning = false;
      _showingActions = false;
      _panelOpen = false;
      _panelPage = WorkspacePanelPage.tabs;
      _panelFileRevision = 0;
    }
  }

  @override
  void dispose() {
    reserveMobileRightEdge(_edgeRoute, false);
    WidgetsBinding.instance.removeObserver(this);
    _cancelPendingSwipeAttach();
    super.dispose();
  }

  @override
  void didHaveMemoryPressure() {
    if (mounted) setState(_warmTabs.clear);
    final client = ref.read(terminalClientProvider(widget.hostId)).value;
    if (client is MobileTerminalCacheControl) {
      (client as MobileTerminalCacheControl).discardTerminalSnapshotCache();
    }
  }

  void _cancelPendingSwipeAttach() {
    _swipeAttachTimer?.cancel();
    _swipeAttachTimer = null;
    _pendingSwipeTabId = null;
  }

  void _openPanel([WorkspacePanelPage? page]) {
    if (!mounted || _closing || ModalRoute.of(context)?.isCurrent == false) {
      return;
    }
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() {
      _panelOpen = true;
      if (page != null) _panelPage = page;
    });
  }

  void _closePanel() {
    if (!mounted || !_panelOpen) return;
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() => _panelOpen = false);
  }

  /// Keep tab chips in a stable order while switching: pinned tabs first,
  /// preserving the relative order of already-shown tabs so background activity
  /// never moves chips under the user's thumb.
  List<MobileExistingTabEntry> _orderedEntries(
    List<MobileExistingTabEntry> source,
  ) {
    final byId = <String, MobileExistingTabEntry>{
      for (final entry in source) entry.tab.id: entry,
    };
    _tabOrder.removeWhere((id) => !byId.containsKey(id));
    final seen = _tabOrder.toSet();
    for (final entry in source) {
      if (seen.add(entry.tab.id)) {
        _tabOrder.add(entry.tab.id);
      }
    }
    final ordered = <MobileExistingTabEntry>[
      for (final id in _tabOrder) ?byId[id],
    ];
    return <MobileExistingTabEntry>[
      ...ordered.where((entry) => entry.tab.isPinned),
      ...ordered.where((entry) => !entry.tab.isPinned),
    ];
  }

  MobileExistingTabEntry? _selectedEntry(List<MobileExistingTabEntry> entries) {
    if (entries.isEmpty) return null;
    for (final entry in entries) {
      if (entry.tab.id == _selectedTabId &&
          (_requiredInitialSessionId == null ||
              entry.tab.terminalSessionId == _requiredInitialSessionId)) {
        return entry;
      }
    }
    if (_requiredInitialSessionId != null) return null;
    return entries.first;
  }

  void _select(MobileExistingTabEntry entry, {bool fromSwipe = false}) {
    if (!mounted || _closing || ModalRoute.of(context)?.isCurrent == false) {
      return;
    }
    FocusManager.instance.primaryFocus?.unfocus();
    final defer =
        fromSwipe &&
        _selectedTabId != entry.tab.id &&
        !_warmTabs.containsKey(entry.tab.id);
    _cancelPendingSwipeAttach();
    widget.onWorkspaceVisited?.call(entry.workspace.id);
    setState(() {
      _pendingSwipeTabId = defer ? entry.tab.id : null;
      _selectedTabId = entry.tab.id;
      _requiredInitialSessionId = null;
    });
    if (defer) {
      final hostId = widget.hostId;
      _swipeAttachTimer = Timer(_swipeAttachDelay, () {
        if (!mounted ||
            widget.hostId != hostId ||
            _pendingSwipeTabId != entry.tab.id ||
            ModalRoute.of(context)?.isActive == false) {
          return;
        }
        setState(_cancelPendingSwipeAttach);
      });
    }
  }

  void _swipeTab(
    List<MobileExistingTabEntry> ordered,
    String fromTabId,
    int direction,
  ) {
    if (!mounted ||
        ModalRoute.of(context)?.isCurrent == false ||
        _creating ||
        _closing) {
      return;
    }
    final index = ordered.indexWhere((entry) => entry.tab.id == fromTabId);
    final next = index + direction;
    if (index < 0 || next < 0 || next >= ordered.length) return;
    _select(ordered[next], fromSwipe: true);
  }

  Set<String> _protectedTabIds() => <String>{
    for (final entry in _drafts.entries)
      if (entry.value.value.text.isNotEmpty ||
          entry.value.sending ||
          entry.value.unconfirmed)
        entry.key,
  };

  Widget _terminalTab(
    MobileExistingTabEntry entry, {
    required bool active,
    required MobileTerminalClient? client,
    bool deferAttachment = false,
    ValueChanged<int>? onSwipe,
  }) {
    final tab = entry.tab;
    final hostId = widget.hostId;
    final scope = (hostId, entry.workspace.id);
    return AgentTurnReadReceipt(
      key: ValueKey((hostId, entry.workspace.id, tab.id)),
      hostId: hostId,
      tabId: tab.id,
      active: active,
      child: MobileAgentLinkNotice(
        hostId: hostId,
        tabId: tab.id,
        active: active,
        child: TerminalTabView(
          key: ValueKey((hostId, entry.workspace.id, tab.id)),
          hostId: hostId,
          workspaceId: entry.workspace.id,
          tabId: tab.id,
          expectedSessionId: tab.terminalSessionId,
          active: active,
          deferAttachment: deferAttachment,
          chatEntrance: _chatEntrance,
          onSwipeTab: onSwipe,
          replayCache: _replayCache,
          replayCacheKey: _cacheKey(entry.workspace.id, tab.id),
          onEvictWarm: () {
            if (!mounted ||
                widget.hostId != hostId ||
                _selectedTabId == tab.id ||
                !_warmTabs.containsKey(tab.id)) {
              return;
            }
            setState(() => _warmTabs.remove(tab.id));
          },
          initialDraft: client == null
              ? null
              : _visits.draftFor(scope, tab, client),
          draftModel: _drafts.putIfAbsent(
            tab.id,
            () => TerminalComposeDraft(
              client == null ? null : _visits.draftFor(scope, tab, client),
            ),
          ),
          onDraftChanged: (draft) {
            if (!mounted || widget.hostId != hostId) return;
            final current = ref.read(terminalClientProvider(hostId));
            if (current is! AsyncData || current.isLoading) return;
            final source = current.value;
            if (source == null) return;
            _visits.rememberDraft(scope, tab, source, draft);
          },
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final hostId = widget.hostId;
    ref.listen(terminalClientProvider(hostId), (previous, next) {
      if (!mounted || widget.hostId != hostId) return;
      if (next is! AsyncData || !identical(previous?.value, next.value)) {
        final source = previous?.value;
        if (source != null) _replayCache.invalidateSource(source);
      }
    });

    final catalogAsync = ref.watch(mobileExistingTabsProvider(hostId));
    final clientState = ref.watch(terminalClientProvider(hostId));
    final titleClient = ref.watch(workspaceClientProvider(hostId)).value;
    final presenceList = ref
        .watch(agentPresenceControllerProvider(hostId))
        .value;
    final presenceByIdentity = <(String, String, String), AgentPresenceSummary>{
      if (presenceList != null)
        for (final item in presenceList)
          (item.workspaceId, item.tabId, item.terminalSessionId): item,
    };
    AgentPresenceSummary? presenceFor(MobileExistingTabEntry entry) =>
        presenceByIdentity[(
          entry.workspace.id,
          entry.tab.id,
          entry.tab.terminalSessionId,
        )] ??
        entry.agent;

    final client = clientState is AsyncData && !clientState.isLoading
        ? clientState.value
        : null;
    if (client == null || !identical(_warmClient, client)) {
      _warmTabs.clear();
      _warmClient = client;
    }

    final rawEntries = catalogAsync.value?.entries ?? widget.initialEntries;
    final ordered = _orderedEntries(rawEntries);
    final entriesById = <String, MobileExistingTabEntry>{
      for (final entry in ordered) entry.tab.id: entry,
    };
    final sessionCounts = <String, int>{};
    for (final entry in ordered) {
      sessionCounts.update(
        entry.tab.terminalSessionId,
        (count) => count + 1,
        ifAbsent: () => 1,
      );
    }

    _entries = ordered;
    final selectedEntry = _selectedEntry(ordered);
    final selectedIndex = selectedEntry == null
        ? -1
        : ordered.indexWhere((entry) => entry.tab.id == selectedEntry.tab.id);

    bool eligible(
      MobileExistingTabEntry entry,
      AsyncValue<TerminalTabSession> state,
    ) {
      final session = state.value;
      return client != null &&
          state is AsyncData &&
          !state.isLoading &&
          session != null &&
          session.running &&
          session.sessionId == entry.tab.terminalSessionId &&
          sessionCounts[session.sessionId] == 1 &&
          identical(session.replaySource, client);
    }

    _warmTabs.removeWhere((tabId, warm) {
      final entry = entriesById[tabId];
      return entry == null ||
          entry.workspace.id != warm.workspaceId ||
          entry.tab.terminalSessionId != warm.sessionId ||
          sessionCounts[warm.sessionId] != 1;
    });
    for (final id in _warmTabs.keys.toList()) {
      if (id == selectedEntry?.tab.id) continue;
      final entry = entriesById[id]!;
      final state = ref.read(terminalSessionControllerProvider(hostId, id));
      if (!eligible(entry, state)) _warmTabs.remove(id);
    }

    final deferAttachment =
        selectedEntry != null &&
        _pendingSwipeTabId == selectedEntry.tab.id &&
        !_warmTabs.containsKey(selectedEntry.tab.id);

    if (selectedEntry != null && !deferAttachment) {
      final tab = selectedEntry.tab;
      final session = ref.watch(
        terminalSessionControllerProvider(hostId, tab.id),
      );
      _warmTabs.remove(tab.id);
      if (eligible(selectedEntry, session)) {
        _warmTabs[tab.id] = (
          workspaceId: selectedEntry.workspace.id,
          sessionId: tab.terminalSessionId,
        );
        while (_warmTabs.length > _warmTabLimit) {
          _warmTabs.remove(_warmTabs.keys.first);
        }
      }
      ref.listen(terminalSessionControllerProvider(hostId, tab.id), (
        previous,
        next,
      ) {
        if (next case AsyncError(:final error)
            when error is DesktopReclaimedTerminal) {
          ScaffoldMessenger.of(context).showSnackBar(
            const SnackBar(
              content: MobileText('Desktop took back the terminal'),
            ),
          );
          if (!_closing &&
              !_showingActions &&
              ModalRoute.of(context)?.isCurrent == true) {
            unawaited(Navigator.of(context).maybePop());
          }
        }
      });
    }

    while (_warmTabs.length -
            (_warmTabs.containsKey(selectedEntry?.tab.id) ? 1 : 0) >
        _warmTabLimit - 1) {
      final oldest = _warmTabs.keys.firstWhere(
        (id) => id != selectedEntry?.tab.id,
      );
      _warmTabs.remove(oldest);
    }

    final canSwipe =
        selectedEntry != null &&
        selectedIndex >= 0 &&
        ordered.length > 1 &&
        !_creating &&
        !_closing;
    final ValueChanged<int>? onSwipe = canSwipe
        ? (direction) => _swipeTab(ordered, selectedEntry.tab.id, direction)
        : null;
    final canGenerateTitle =
        titleClient is MobileAgentTitleClient &&
        (titleClient as MobileAgentTitleClient).supportsAgentTitles;
    final canUseAutomaticTitle =
        titleClient is MobileAutomaticTabTitleClient &&
        (titleClient as MobileAutomaticTabTitleClient)
            .supportsAutomaticTabTitle;
    final canPin =
        titleClient is MobileObservedTabPinClient &&
        (titleClient as MobileObservedTabPinClient).supportsTabPin;
    final canRename = titleClient?.supportsTabRename == true;
    final canOpenAgent =
        titleClient is MobileAgentTerminalClient &&
        (titleClient as MobileAgentTerminalClient).supportsAgentTerminals;
    final headerTitle = selectedEntry == null
        ? mobileText(context, 'Tabs')
        : '${selectedEntry.projectName} / ${selectedEntry.workspace.name}';

    return PopScope(
      canPop: !_panelOpen && !_closing,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop && mounted && _panelOpen && !_closing) {
          _closePanel();
        }
      },
      child: Stack(
        fit: StackFit.expand,
        children: <Widget>[
          AbsorbPointer(
            absorbing: _closing || _panelOpen,
            child: Scaffold(
              resizeToAvoidBottomInset: !_panelOpen && !_chatOpen,
              bottomNavigationBar: selectedEntry != null
                  ? null
                  : _chatEntrance(bar: true),
              appBar: AppBar(
                centerTitle: true,
                toolbarHeight: AleraTokens.minTapTarget,
                title: WorkspaceTabSwipeRegion(
                  key: ValueKey(
                    'cross-project-swipe-title-${selectedEntry?.tab.id}',
                  ),
                  enabled: canSwipe,
                  onSwitch: onSwipe ?? (_) {},
                  child: Tooltip(
                    message: headerTitle,
                    child: InkWell(
                      onTap: _closing
                          ? null
                          : () => _openPanel(WorkspacePanelPage.tabs),
                      child: SizedBox(
                        height: AleraTokens.minTapTarget,
                        child: LayoutBuilder(
                          builder: (context, constraints) {
                            if (constraints.maxWidth < 72) {
                              return const Center(
                                child: Icon(Icons.list_alt_outlined),
                              );
                            }
                            return Row(
                              mainAxisSize: .min,
                              children: <Widget>[
                                const Icon(
                                  Icons.list_alt_outlined,
                                  size:
                                      AleraTokens.space20 - AleraTokens.space2,
                                ),
                                const SizedBox(width: AleraTokens.space4),
                                Flexible(
                                  child: Text(headerTitle, overflow: .ellipsis),
                                ),
                                if (canSwipe &&
                                    constraints.maxWidth >= 110) ...<Widget>[
                                  const SizedBox(width: AleraTokens.space4),
                                  Text(
                                    '${selectedIndex + 1}/${ordered.length}',
                                    style: Theme.of(context)
                                        .textTheme
                                        .labelSmall,
                                  ),
                                ],
                              ],
                            );
                          },
                        ),
                      ),
                    ),
                  ),
                ),
                actions: <Widget>[
                  IconButton(
                    tooltip: mobileText(context, 'Open workspace panel'),
                    icon: const Icon(Icons.view_sidebar_outlined),
                    onPressed: _closing ? null : () => _openPanel(),
                  ),
                ],
                bottom: ordered.isNotEmpty
                    ? PreferredSize(
                        preferredSize: const Size.fromHeight(
                          AleraTokens.tabStripHeight,
                        ),
                        child: CrossProjectTabStrip(
                          key: ValueKey(('cross-project-strip', hostId)),
                          entries: ordered,
                          selectedTabId: selectedEntry?.tab.id,
                          presenceFor: presenceFor,
                          creating: _creating || _closing,
                          onSelect: _select,
                          onClose: (entry) => unawaited(_closeEntry(entry)),
                          onActions: (entry) => unawaited(
                            _showEntryActions(
                              entry,
                              canRename: canRename,
                              canGenerateTitle: canGenerateTitle,
                              canUseAutomaticTitle: canUseAutomaticTitle,
                              canPin: canPin,
                            ),
                          ),
                          onNewAgent: canOpenAgent
                              ? () => unawaited(_newAgent(selectedEntry))
                              : null,
                        ),
                      )
                    : null,
              ),
              body: SafeArea(
                child: DirectionalTabTransition(
                  key: ValueKey(('cross-project-body', hostId)),
                  pageIdentity: selectedEntry?.tab.id,
                  index: selectedIndex,
                  child: Stack(
                    fit: StackFit.expand,
                    children: <Widget>[
                      for (final id in _warmTabs.keys)
                        if (id != selectedEntry?.tab.id)
                          WarmWorkspaceTabSlot(
                            key: ValueKey<Object>((
                              hostId,
                              entriesById[id]!.workspace.id,
                              id,
                            )),
                            active: false,
                            child: _terminalTab(
                              entriesById[id]!,
                              active: false,
                              client: client,
                            ),
                          ),
                      WarmWorkspaceTabSlot(
                        key: ValueKey<Object>((
                          hostId,
                          selectedEntry?.workspace.id,
                          selectedEntry?.tab.id,
                        )),
                        active: true,
                        child: selectedEntry != null
                            ? _terminalTab(
                                selectedEntry,
                                active: true,
                                client: client,
                                deferAttachment: deferAttachment,
                                onSwipe: onSwipe,
                              )
                            : Center(
                                child: Padding(
                                  padding: AleraTokens.contentPadding,
                                  child: Column(
                                    mainAxisSize: .min,
                                    children: <Widget>[
                                      Icon(
                                        Icons.terminal,
                                        size: AleraTokens.emptyIcon,
                                        color: Theme.of(context)
                                            .colorScheme
                                            .onSurfaceVariant,
                                      ),
                                      const SizedBox(
                                        height: AleraTokens.spaceLg,
                                      ),
                                      Text(
                                        mobileText(
                                          context,
                                          ordered.isEmpty
                                              ? 'No tabs yet'
                                              : 'Terminal unavailable',
                                        ),
                                        style: Theme.of(context)
                                            .textTheme
                                            .titleLarge,
                                      ),
                                    ],
                                  ),
                                ),
                              ),
                      ),
                    ],
                  ),
                ),
              ),
            ),
          ),
          Positioned.fill(
            child: WorkspaceSidePanel(
              key: ValueKey(('cross-project-panel', hostId)),
              open: _panelOpen,
              enabled: !_closing,
              page: _panelPage,
              onOpen: () => _openPanel(),
              onClose: _closePanel,
              onPageChanged: (page) {
                if (mounted && _panelOpen && _panelPage != page) {
                  setState(() => _panelPage = page);
                }
              },
              onQuickKeys: () => Navigator.of(context).push<void>(
                MaterialPageRoute<void>(
                  builder: (_) => const TerminalKeysSettingsScreen(),
                ),
              ),
              pageBuilder: (page) {
                final activeWorkspace = selectedEntry?.workspace;
                final fileClient = titleClient is MobileCodexWorkspaceClient
                    ? titleClient as MobileCodexWorkspaceClient
                    : null;
                return switch (page) {
                  WorkspacePanelPage.files =>
                    activeWorkspace != null &&
                            fileClient?.supportsWorkspaceDirectoryBrowse == true
                        ? WorkspaceDirectoryBrowserScreen(
                            key: ValueKey((hostId, activeWorkspace.id)),
                            hostId: hostId,
                            workspaceId: activeWorkspace.id,
                            workspaceName: activeWorkspace.name,
                            refreshRevision: _panelFileRevision,
                          )
                        : Center(
                            child:
                                activeWorkspace != null &&
                                    fileClient?.supportsCodexWorkspaceFiles ==
                                        true
                                ? FilledButton.icon(
                                    onPressed: () => _openWorkspaceFiles(
                                      fileClient!,
                                      activeWorkspace,
                                    ),
                                    icon: const Icon(Icons.folder_open),
                                    label: const MobileText('Browse Files'),
                                  )
                                : const MobileText(
                                    'Workspace files unavailable',
                                  ),
                          ),
                  WorkspacePanelPage.git =>
                    activeWorkspace != null &&
                            fileClient?.supportsWorkspaceGitStatus == true
                        ? WorkspaceGitStatusScreen(
                            key: ValueKey((
                              hostId,
                              activeWorkspace.id,
                              fileClient,
                            )),
                            hostId: hostId,
                            workspaceId: activeWorkspace.id,
                            workspaceName: activeWorkspace.name,
                            refreshRevision: _panelFileRevision,
                          )
                        : const Center(
                            child: MobileText('Source control unavailable'),
                          ),
                  WorkspacePanelPage.search =>
                    activeWorkspace != null
                        ? WorkspacePanelSearch(
                            key: ValueKey((hostId, activeWorkspace.id)),
                            hostId: hostId,
                            workspaceId: activeWorkspace.id,
                            onFilesChanged: () {
                              if (mounted && widget.hostId == hostId) {
                                setState(() => _panelFileRevision++);
                              }
                            },
                          )
                        : const Center(
                            child: MobileText('Workspace files unavailable'),
                          ),
                  WorkspacePanelPage.tabs => CrossProjectTabNavigator(
                    entries: ordered,
                    selectedTabId: selectedEntry?.tab.id,
                    presenceFor: presenceFor,
                    protectedIds: _protectedTabIds(),
                    onChoose: (entry) {
                      _closePanel();
                      _select(entry);
                    },
                    onActions: (entry) {
                      _closePanel();
                      unawaited(
                        _showEntryActions(
                          entry,
                          canRename: canRename,
                          canGenerateTitle: canGenerateTitle,
                          canUseAutomaticTitle: canUseAutomaticTitle,
                          canPin: canPin,
                        ),
                      );
                    },
                  ),
                  WorkspacePanelPage.quotas => AgentQuotasPanel(
                    key: ValueKey(hostId),
                    hostId: hostId,
                  ),
                };
              },
            ),
          ),
        ],
      ),
    );
  }
}
