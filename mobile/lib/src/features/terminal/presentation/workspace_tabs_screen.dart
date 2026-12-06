import 'dart:async';
import 'dart:math';

import 'package:alera_mobile/src/features/runtime/domain/agent_profile_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_rename_dialog.dart';
import 'package:alera_mobile/src/design_system/layout/directional_tab_transition.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/terminal/application/agent_presence_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/tabs_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/application/workspace_tab_visit_cache.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_session_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_tab_session.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_keys_settings_screen.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_tab_view.dart';
import 'package:alera_mobile/src/features/terminal/presentation/mobile_terminal_replay_cache.dart';
import 'package:alera_mobile/src/features/terminal/presentation/mobile_terminal_replay_cache_provider.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tab_swipe_region.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_new_tab_sheet.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/agent_run_state_indicator.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_context_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_navigation.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_status_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

part 'workspace_tab_strip.dart';
part 'workspace_tabs_close.dart';

/// Tabs of one workspace: a horizontally scrollable chip switcher with one
/// tab visible at a time. Splits stay a desktop concept.
class const WorkspaceTabsScreen({
  super.key,
  required final String hostId,
  required final WorkspaceSummary workspace,
  final String? initialTabId,
  final String? initialTerminalSessionId,
  final String? initialAgentConversationId,
  final bool selectFallbackTab = true,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<WorkspaceTabsScreen> createState() =>
      _WorkspaceTabsScreenState();
}

class _WorkspaceTabsScreenState extends ConsumerState<WorkspaceTabsScreen>
    with WidgetsBindingObserver {
  static final Logger _logger = Logger('WorkspaceTabsScreen');
  // The swipe-only settle window fits inside the shared 180ms slide animation.
  // Tapping a chip, opening a deep link or creating a tab attaches immediately.
  static const _swipeAttachDelay = Duration(milliseconds: 140);
  Timer? _swipeAttachTimer;
  String? _pendingSwipeTabId;
  String? _selectedTabId;
  String? _requiredInitialSessionId;
  String? _requiredInitialConversationId;
  bool _creating = false;
  bool _choosingTab = false;
  int _scopeEpoch = 0;
  (String, String) get _scope => (widget.hostId, widget.workspace.id);
  bool _sameScope((String, String) scope, int epoch) =>
      mounted && _scope == scope && _scopeEpoch == epoch;

  (MobileAgentTerminalChoice, String)? _pendingAgentOpen;
  bool _pinning = false;
  late final MobileTerminalReplayCache _replayCache;
  late final WorkspaceTabVisitCache _visits;
  WorkspaceTabSelection? _rememberedSelection;
  (String, String, String) _cacheKey(String tabId) =>
      (widget.hostId, widget.workspace.id, tabId);

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _cancelPendingSwipeAttach();
    super.dispose();
  }

  @override
  void didHaveMemoryPressure() {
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

  void _select(WorkspaceTabSummary tab, {bool fromSwipe = false}) {
    if (!mounted || ModalRoute.of(context)?.isCurrent == false) return;
    final tabs = ref
        .read(tabsControllerProvider(widget.hostId, widget.workspace.id))
        .value;
    final selected = tabs == null ? null : _selectedTab(tabs);
    FocusManager.instance.primaryFocus?.unfocus();
    final defer = fromSwipe && selected?.id != tab.id;
    _cancelPendingSwipeAttach();
    setState(() {
      _pendingSwipeTabId = defer ? tab.id : null;
      _selectedTabId = tab.id;
      _rememberedSelection = null;
      _requiredInitialSessionId = null;
      _requiredInitialConversationId = null;
    });
    if (defer) {
      final scope = _scope;
      final epoch = _scopeEpoch;
      _swipeAttachTimer = Timer(_swipeAttachDelay, () {
        if (!_sameScope(scope, epoch) ||
            _pendingSwipeTabId != tab.id ||
            ModalRoute.of(context)?.isActive == false) {
          return;
        }
        setState(_cancelPendingSwipeAttach);
      });
    }
  }

  void _swipeTab(String from, int direction) {
    if (!mounted || ModalRoute.of(context)?.isCurrent == false || _creating) {
      return;
    }
    final tabs = ref
        .read(tabsControllerProvider(widget.hostId, widget.workspace.id))
        .value;
    if (tabs == null || _selectedTab(tabs)?.id != from) return;
    final ordered = _orderedTabs(tabs)
        .where(
          (tab) => tab.isTerminal && tab.workspaceId == widget.workspace.id,
        )
        .toList();
    final index = ordered.indexWhere((tab) => tab.id == from);
    final next = index + direction;
    if (index < 0 || next < 0 || next >= ordered.length) return;
    _select(ordered[next], fromSwipe: true);
  }

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _replayCache = ref.read(mobileTerminalReplayCacheProvider);
    _visits = ref.read(workspaceTabVisitCacheProvider);
    _restoreSelection();
  }

  void _restoreSelection() {
    _selectedTabId = widget.initialTabId;
    _rememberedSelection =
        widget.initialTabId == null && widget.selectFallbackTab
        ? _visits.selectionFor(_scope)
        : null;
    _requiredInitialSessionId = widget.initialTerminalSessionId;
    _requiredInitialConversationId = widget.initialAgentConversationId;
  }

  @override
  void didUpdateWidget(WorkspaceTabsScreen oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.hostId != widget.hostId ||
        oldWidget.workspace.id != widget.workspace.id) {
      _scopeEpoch++;
      _cancelPendingSwipeAttach();
      _restoreSelection();
      _creating = false;
      _choosingTab = false;
      _pinning = false;
      _pendingAgentOpen = null;
    }
  }

  Future<void> _openWorkspaceFiles(MobileCodexWorkspaceClient client) async {
    try {
      await openMobileWorkspaceFiles(
        context,
        client: client,
        hostId: widget.hostId,
        workspace: widget.workspace,
      );
    } on Object catch (error, stackTrace) {
      _logger.warning('Could not browse workspace files.', error, stackTrace);
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(content: Text('Could not browse files: $error')),
        );
      }
    }
  }

  Future<MobileAgentTerminalCatalog?> _loadAgentCatalog() async {
    final client = await ref.read(
      workspaceClientProvider(widget.hostId).future,
    );
    if (client is! MobileAgentTerminalClient ||
        !(client as MobileAgentTerminalClient).supportsAgentTerminals) {
      return null;
    }
    return (client as MobileAgentTerminalClient).listAgentTerminalChoices();
  }

  String _newAgentMutationId() {
    final random = Random.secure();
    final nonce = List.generate(
      16,
      (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ).join();
    return 'mobile-tab-agent-$nonce';
  }

  Future<void> _createTab() async {
    if (_creating || _choosingTab) return;
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() => _choosingTab = true);
    try {
      final selection = await showMobileNewTabSheet(
        context,
        loadCatalog: _loadAgentCatalog,
        pendingAgent: _pendingAgentOpen?.$1,
      );
      if (selection == null ||
          !mounted ||
          ModalRoute.of(context)?.isCurrent == false) {
        return;
      }
      if (selection.action == MobileNewTabAction.discard) {
        final confirmed = await showDialog<bool>(
          context: context,
          builder: (context) => AlertDialog(
            title: const Text('Discard pending request?'),
            content: const Text(
              'This does not close any Agent the Host may already have opened. Check the existing tabs before starting a new Agent.',
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.of(context).pop(false),
                child: const Text('Cancel'),
              ),
              TextButton(
                onPressed: () => Navigator.of(context).pop(true),
                child: const Text('Discard'),
              ),
            ],
          ),
        );
        if (mounted && confirmed == true) {
          _pendingAgentOpen = null;
        }
        return;
      }
      setState(() {
        _choosingTab = false;
        _creating = true;
      });
      final controller = ref.read(
        tabsControllerProvider(widget.hostId, widget.workspace.id).notifier,
      );
      final String tabId;
      if (selection.action == MobileNewTabAction.terminal) {
        tabId = await controller.createTerminalTab();
      } else {
        if (selection.action == MobileNewTabAction.agent) {
          _pendingAgentOpen = (selection.agent!, _newAgentMutationId());
        }
        final pending = _pendingAgentOpen;
        if (pending == null) return;
        tabId = await controller.createAgentTab(pending.$1, pending.$2);
        _pendingAgentOpen = null;
      }
      if (mounted && ModalRoute.of(context)?.isCurrent != false) {
        setState(() {
          _selectedTabId = tabId;
          _requiredInitialSessionId = null;
          _requiredInitialConversationId = null;
        });
      }
    } on Object catch (error, stackTrace) {
      // Keep the original immutable request for an uncertain Agent launch.
      // Do not include Host-provided paths/commands in the visible error.
      _logger.warning(
        'Could not confirm new tab: ${error.runtimeType}',
        null,
        stackTrace,
      );
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: Text(
              _pendingAgentOpen == null
                  ? 'Could not create tab. Check the Host connection.'
                  : 'Agent open not confirmed. Use New Tab to retry the same request.',
            ),
          ),
        );
      }
    } finally {
      if (mounted) {
        setState(() {
          _choosingTab = false;
          _creating = false;
        });
      }
    }
  }

  Future<void> _renameTab(WorkspaceTabSummary tab) async {
    final title = await showDialog<String>(
      context: context,
      builder: (_) => AleraRenameDialog(
        title: 'Rename Tab',
        labelText: 'Tab Title',
        initialValue: tab.displayTitle,
      ),
    );
    if (title == null || !mounted) return;
    try {
      await ref
          .read(
            tabsControllerProvider(widget.hostId, widget.workspace.id).notifier,
          )
          .renameTab(tab, title);
    } on Object catch (error, stackTrace) {
      _logger.warning('Could not rename workspace tab.', error, stackTrace);
      if (mounted) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text('Could not rename tab: $error')));
      }
    }
  }

  bool get _supportsContext {
    final client = ref.read(workspaceClientProvider(widget.hostId)).value;
    return client is MobileAgentContextClient &&
        (client as MobileAgentContextClient).supportsAgentContext;
  }

  Future<void> _showTabActions(
    WorkspaceTabSummary tab, {
    required bool canRename,
    required bool canGenerateTitle,
    required bool canPin,
  }) async {
    final action = await showModalBottomSheet<String>(
      context: context,
      builder: (context) => SafeArea(
        child: Column(
          mainAxisSize: .min,
          children: <Widget>[
            if (tab.contextOwner != null && _supportsContext)
              ListTile(
                leading: const Icon(Icons.summarize_outlined),
                title: const Text('View Agent Context'),
                onTap: () => Navigator.of(context).pop('context'),
              ),
            if (canPin && tab.canPin)
              ListTile(
                leading: Icon(
                  tab.isPinned ? Icons.push_pin : Icons.push_pin_outlined,
                ),
                title: Text(tab.isPinned ? 'Unpin Tab' : 'Pin Tab'),
                enabled: !_pinning,
                onTap: () => Navigator.of(context).pop('pin'),
              ),
            if (canRename)
              ListTile(
                leading: const Icon(Icons.edit_outlined),
                title: const Text('Rename Tab'),
                onTap: () => Navigator.of(context).pop('rename'),
              ),
            if (canGenerateTitle && tab.isTerminal)
              ListTile(
                leading: const Icon(Icons.auto_awesome_outlined),
                title: Text(
                  tab.payload['agentTitleStatus'] == 'generating'
                      ? 'Generating title...'
                      : tab.payload['agentTitleSource'] == 'generated'
                      ? 'Regenerate Title'
                      : 'Generate Title',
                ),
                enabled: tab.payload['agentTitleStatus'] != 'generating',
                onTap: () => Navigator.of(context).pop('generateTitle'),
              ),
            if (tab.isTerminal)
              ListTile(
                leading: const Icon(Icons.close),
                title: const Text('Close Tab'),
                onTap: () => Navigator.of(context).pop('close'),
              ),
          ],
        ),
      ),
    );
    if (!mounted) return;
    if (action == 'generateTitle') {
      final messenger = ScaffoldMessenger.of(context);
      try {
        await ref
            .read(
              tabsControllerProvider(
                widget.hostId,
                widget.workspace.id,
              ).notifier,
            )
            .generateTitle(tab);
      } on Object catch (error, stackTrace) {
        _logger.warning('Could not generate agent title.', error, stackTrace);
        if (messenger.mounted) {
          messenger.showSnackBar(
            SnackBar(content: Text('Could not generate title: $error')),
          );
        }
      }
    }
    if (action == 'context' && mounted) {
      await Navigator.of(context).push(
        MaterialPageRoute<void>(
          builder: (_) => MobileAgentContextScreen(
            hostId: widget.hostId,
            title: tab.displayTitle,
            workspaceName: widget.workspace.name,
            owner: tab.contextOwner,
          ),
        ),
      );
    }
    if (action == 'pin' && !_pinning) {
      // Preserve the currently visible Tab even when the pinned-first strip
      // changes ordering. No PTY detach or replacement is required.
      final currentTabs = ref
          .read(tabsControllerProvider(widget.hostId, widget.workspace.id))
          .value;
      final currentTab = currentTabs == null ? null : _selectedTab(currentTabs);
      setState(() {
        _pinning = true;
        if (currentTab != null) _selectedTabId = currentTab.id;
      });
      try {
        await ref
            .read(
              tabsControllerProvider(
                widget.hostId,
                widget.workspace.id,
              ).notifier,
            )
            .setPinned(tab, !tab.isPinned);
      } on Object catch (error, stackTrace) {
        _logger.warning('Could not change Terminal pin.', error, stackTrace);
        if (mounted) {
          ScaffoldMessenger.of(context).showSnackBar(
            SnackBar(content: Text('Could not confirm pin: $error')),
          );
        }
      } finally {
        if (mounted) setState(() => _pinning = false);
      }
    }
    if (action == 'rename') await _renameTab(tab);
    if (action == 'close') await _closeTab(tab);
  }

  WorkspaceTabSummary? _selectedTab(List<WorkspaceTabSummary> tabs) {
    final supported = tabs
        .where(
          (tab) => tab.isTerminal && tab.workspaceId == widget.workspace.id,
        )
        .toList();
    if (supported.isEmpty) {
      return null;
    }
    for (final tab in supported) {
      if (tab.id == _selectedTabId &&
          tab.workspaceId == widget.workspace.id &&
          (_requiredInitialSessionId == null ||
              tab.terminalSessionId == _requiredInitialSessionId) &&
          (_requiredInitialConversationId == null ||
              tab.contextOwner?.conversationId ==
                  _requiredInitialConversationId)) {
        return tab;
      }
    }
    if (!widget.selectFallbackTab ||
        _requiredInitialSessionId != null ||
        _requiredInitialConversationId != null) {
      return null;
    }
    final remembered = _rememberedSelection;
    if (_selectedTabId == null && remembered != null) {
      for (final tab in supported) {
        if (tab.id == remembered.tabId &&
            tab.terminalSessionId == remembered.sessionId) {
          return tab;
        }
      }
    }
    return supported.first;
  }

  /// Agent state per tab, so a chip can say whether its agent is working or
  /// waiting without opening it. Absent while presence is still loading, which
  /// leaves the chip exactly as it was before.
  Map<String, AgentPresenceSummary> _presenceByTabId() {
    final presence = ref
        .watch(agentPresenceControllerProvider(widget.hostId))
        .value;
    if (presence == null) {
      return const <String, AgentPresenceSummary>{};
    }
    return <String, AgentPresenceSummary>{
      for (final summary in presence)
        if (summary.workspaceId == widget.workspace.id) summary.tabId: summary,
    };
  }

  @override
  Widget build(BuildContext context) {
    final scope = _scope;
    final epoch = _scopeEpoch;
    ref.listen(terminalClientProvider(widget.hostId), (previous, next) {
      if (!_sameScope(scope, epoch)) return;
      if (next is! AsyncData || !identical(previous?.value, next.value)) {
        final source = previous?.value;
        if (source != null) _replayCache.invalidateSource(source);
      }
    });
    final tabsProvider = tabsControllerProvider(
      widget.hostId,
      widget.workspace.id,
    );
    ref.listen(tabsProvider, (previous, next) {
      final before = previous?.value;
      final after = next.value;
      if (!_sameScope(scope, epoch) ||
          next is! AsyncData ||
          next.isLoading ||
          after == null) {
        return;
      }
      _replayCache.reconcileWorkspace(scope.$1, scope.$2, {
        for (final tab in after)
          if (tab.workspaceId == scope.$2 && tab.isTerminal)
            tab.id: tab.terminalSessionId,
      });
      if (before == null) return;
      final current = {for (final tab in after) tab.id: tab};
      _replayCache.invalidateTabs([
        for (final tab in before)
          if (current[tab.id] == null ||
              current[tab.id]!.workspaceId != tab.workspaceId ||
              current[tab.id]!.terminalSessionId != tab.terminalSessionId)
            _cacheKey(tab.id),
      ]);
    });
    final tabs = ref.watch(tabsProvider);
    final clientState = ref.watch(terminalClientProvider(widget.hostId));
    final liveTabs = tabs.value
        ?.where((tab) => tab.workspaceId == scope.$2)
        .toList();
    final selectedTab = liveTabs == null ? null : _selectedTab(liveTabs);
    final client = clientState is AsyncData && !clientState.isLoading
        ? clientState.value
        : null;
    if (tabs is AsyncData &&
        !tabs.isLoading &&
        selectedTab != null &&
        client != null &&
        ModalRoute.of(context)?.isCurrent != false) {
      _visits.rememberSelection(scope, selectedTab);
      if (_selectedTabId == null) {
        _rememberedSelection = (
          tabId: selectedTab.id,
          sessionId: selectedTab.terminalSessionId,
        );
      }
    }
    // A cold visit can display bounded cached metadata on the same client,
    // but never create a session provider or enable actions until listTabs
    // returns a current authoritative list.
    final cachedTabs =
        liveTabs == null && tabs.isLoading && !tabs.hasError && client != null
        ? _visits.cachedTabs(scope, client)
        : null;
    final cachedSelected = cachedTabs == null ? null : _selectedTab(cachedTabs);
    final displayedTabs = liveTabs ?? cachedTabs;
    final deferAttachment =
        selectedTab != null && _pendingSwipeTabId == selectedTab.id;
    final ordered = liveTabs == null
        ? const <WorkspaceTabSummary>[]
        : _orderedTabs(liveTabs)
              .where(
                (tab) =>
                    tab.isTerminal && tab.workspaceId == widget.workspace.id,
              )
              .toList();
    final selectableCount = ordered.length;
    final selectedIndex = ordered.indexWhere(
      (tab) => tab.id == selectedTab?.id,
    );
    final canSwipe =
        selectedTab != null &&
        selectedIndex >= 0 &&
        selectableCount > 1 &&
        !_creating &&
        !_choosingTab;
    final ValueChanged<int>? onSwipe = canSwipe
        ? (direction) => _swipeTab(selectedTab.id, direction)
        : null;
    final titleClient = ref.watch(workspaceClientProvider(widget.hostId)).value;
    final canGenerateTitle =
        titleClient is MobileAgentTitleClient &&
        (titleClient as MobileAgentTitleClient).supportsAgentTitles;
    final canPin =
        titleClient is MobileObservedTabPinClient &&
        (titleClient as MobileObservedTabPinClient).supportsTabPin;
    final canRename =
        ref
            .watch(workspaceClientProvider(widget.hostId))
            .value
            ?.supportsTabRename ==
        true;
    if (selectedTab case final WorkspaceTabSummary tab
        when tab.isTerminal && !deferAttachment) {
      // The desktop taking the viewport back sends this phone to the
      // workspace list; re-entering the tab simply claims again.
      ref.listen(terminalSessionControllerProvider(widget.hostId, tab.id), (
        previous,
        next,
      ) {
        if (next case AsyncError(:final error)
            when error is DesktopReclaimedTerminal) {
          ScaffoldMessenger.of(context).showSnackBar(
            const SnackBar(content: Text('Desktop took back the terminal')),
          );
          Navigator.of(context).pop();
        }
      });
    }
    return Scaffold(
      appBar: AppBar(
        centerTitle: true,
        // This screen stacks a title row and a tab strip. The default 56dp
        // toolbar leaves ~18dp of dead space under the title before the chips
        // start; 48dp still fits the back button exactly.
        toolbarHeight: AleraTokens.minTapTarget,
        title: WorkspaceTabSwipeRegion(
          key: ValueKey('workspace-tab-swipe-title-${selectedTab?.id}'),
          enabled: canSwipe,
          onSwitch: onSwipe ?? (_) {},
          child: Tooltip(
            message: canSwipe
                ? 'Swipe left or right to switch terminal tabs'
                : widget.workspace.name,
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Flexible(
                  child: Text(widget.workspace.name, overflow: .ellipsis),
                ),
                if (canSwipe) ...[
                  const SizedBox(width: AleraTokens.space4),
                  Text(
                    '${selectedIndex + 1}/$selectableCount',
                    style: Theme.of(context).textTheme.labelSmall,
                  ),
                ],
              ],
            ),
          ),
        ),
        actions: <Widget>[
          if (titleClient is MobileCodexWorkspaceClient &&
              (titleClient as MobileCodexWorkspaceClient)
                  .supportsCodexWorkspaceFiles)
            IconButton(
              tooltip: 'Browse Files',
              icon: const Icon(Icons.folder_outlined),
              onPressed: () => _openWorkspaceFiles(
                titleClient as MobileCodexWorkspaceClient,
              ),
            ),
          if (titleClient is MobileCodexWorkspaceClient &&
              (titleClient as MobileCodexWorkspaceClient)
                  .supportsWorkspaceGitStatus)
            IconButton(
              tooltip: 'Source Control',
              icon: const Icon(Icons.account_tree_outlined),
              onPressed: () => Navigator.of(context).push(
                MaterialPageRoute<void>(
                  builder: (_) => WorkspaceGitStatusScreen(
                    hostId: widget.hostId,
                    workspaceId: widget.workspace.id,
                    workspaceName: widget.workspace.name,
                  ),
                ),
              ),
            ),
          IconButton(
            tooltip: 'Terminal Quick Keys',
            icon: const Icon(Icons.keyboard_outlined),
            onPressed: () => Navigator.of(context).push(
              MaterialPageRoute<void>(
                builder: (_) => const TerminalKeysSettingsScreen(),
              ),
            ),
          ),
        ],
        bottom: displayedTabs?.isNotEmpty == true
            ? PreferredSize(
                preferredSize: const .fromHeight(AleraTokens.tabStripHeight),
                child: _TabStrip(
                  tabs: displayedTabs!,
                  selectedTabId: (selectedTab ?? cachedSelected)?.id,
                  creating: _creating,
                  readOnly: liveTabs == null,
                  presenceByTabId: liveTabs == null
                      ? const {}
                      : _presenceByTabId(),
                  onSelect: _select,
                  onClose: _closeTab,
                  onActions: (tab) => _showTabActions(
                    tab,
                    canRename: canRename,
                    canGenerateTitle: canGenerateTitle,
                    canPin: canPin,
                  ),
                  onNewTab: () => unawaited(_createTab()),
                ),
              )
            : null,
      ),
      body: SafeArea(
        // The last known tab list wins over a reload: reconnecting to the host
        // rebuilds this provider, and swapping the body for a spinner disposes
        // the tab's state along with anything it is waiting on, which silently
        // dropped an attachment whose upload was still in flight.
        child: DirectionalTabTransition(
          key: ValueKey(scope),
          pageIdentity: selectedTab?.id,
          index: selectedIndex,
          child: switch (tabs) {
            AsyncValue(value: final tabList?) => switch (selectedTab) {
              final WorkspaceTabSummary tab => TerminalTabView(
                key: ValueKey((scope, tab.id)),
                hostId: widget.hostId,
                workspaceId: tab.workspaceId,
                tabId: tab.id,
                expectedSessionId: tab.terminalSessionId,
                deferAttachment: deferAttachment,
                onSwipeTab: onSwipe,
                replayCache: _replayCache,
                replayCacheKey: (scope.$1, tab.workspaceId, tab.id),
                initialDraft: client == null
                    ? null
                    : _visits.draftFor(scope, tab, client),
                onDraftChanged: (draft) {
                  if (!_sameScope(scope, epoch)) return;
                  final current = ref.read(terminalClientProvider(scope.$1));
                  final confirmed = ref.read(tabsProvider);
                  if (current is! AsyncData ||
                      current.isLoading ||
                      confirmed is! AsyncData ||
                      confirmed.isLoading) {
                    return;
                  }
                  final source = current.value;
                  if (source == null ||
                      !confirmed.requireValue.any(
                        (item) =>
                            item.workspaceId == scope.$2 &&
                            item.isTerminal &&
                            item.id == tab.id &&
                            item.terminalSessionId == tab.terminalSessionId,
                      )) {
                    return;
                  }
                  _visits.rememberDraft(scope, tab, source, draft);
                },
              ),
              null => _EmptyTabs(
                creating: _creating,
                onNewTab: () => unawaited(_createTab()),
                targetUnavailable:
                    tabList.isNotEmpty && !widget.selectFallbackTab,
              ),
            },
            AsyncError(:final error) => Center(
              child: Padding(
                padding: AleraTokens.contentPadding,
                child: Text(error.toString(), textAlign: .center),
              ),
            ),
            _ when cachedTabs != null && client != null =>
              _WorkspaceTabsVerifying(
                cache: _replayCache,
                cacheKey: cachedSelected == null
                    ? null
                    : _cacheKey(cachedSelected.id),
                sessionId: cachedSelected?.terminalSessionId,
                source: client,
              ),
            _ => const Center(child: CircularProgressIndicator()),
          },
        ),
      ),
    );
  }
}
