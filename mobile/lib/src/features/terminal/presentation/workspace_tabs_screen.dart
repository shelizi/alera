import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/navigation/last_opened_location_coordinator.dart';

import 'dart:async';
import 'dart:math';

import 'package:alera_mobile/src/design_system/layout/workspace_panel_scope.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_agent_link.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_entrance.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_worker_route.dart';
import 'package:alera_mobile/src/features/quotas/presentation/agent_quotas_panel.dart';
import 'package:alera_mobile/src/features/runtime/domain/agent_profile_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_retry_policy.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_ai_review_screen.dart';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/app/horizontal_navigation_edges.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_side_panel.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_panel_search.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_directory_browser_screen.dart';
import 'package:alera_mobile/src/design_system/forms/alera_rename_dialog.dart';
import 'package:alera_mobile/src/design_system/layout/directional_tab_transition.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/terminal/application/agent_presence_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/tabs_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/mobile_pending_agent_opens.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/application/workspace_tab_visit_cache.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_session_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_tab_session.dart';
import 'package:alera_mobile/src/features/terminal/domain/terminal_compose_draft.dart';
import 'package:alera_mobile/src/features/terminal/domain/mobile_tab_close_plan.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tab_navigator_screen.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_keys_settings_screen.dart';
import 'package:alera_mobile/src/features/terminal/presentation/agent_turn_read_receipt.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_tab_view.dart';
import 'package:alera_mobile/src/features/terminal/presentation/mobile_terminal_replay_cache.dart';
import 'package:alera_mobile/src/features/terminal/presentation/mobile_terminal_replay_cache_provider.dart';
import 'package:alera_mobile/src/features/terminal/presentation/desktop_web_preview_notice.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tab_swipe_region.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tab_warm_slot.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_new_tab_sheet.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_read_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_history_perf.dart';
import 'package:alera_mobile/src/features/workbench/presentation/agent_run_state_indicator.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_context_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_navigation.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_status_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_history_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_revision_patch_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_working_tree_patch_pane.dart';
import 'package:alera_mobile/src/design_system/forms/alera_search_field.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_markdown_preview.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_text_editor_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_viewer_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

part 'workspace_tab_strip.dart';
part 'workspace_tabs_close.dart';
part 'workspace_tab_git_history.dart';
part 'workspace_tab_git_diff.dart';
part 'workspace_tab_editor.dart';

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
  // The selected terminal plus four recently used ones stay mounted, so
  // returning to one does not reattach or replay scrollback. A retryable
  // socket replacement keeps that set and rebinds it in place. Older tabs
  // use the detached replay cache. An oversized hidden parser and memory
  // pressure still drop a warm view.
  static const _warmTabLimit = 5;
  final _warmTabs = <String, String>{};
  MobileTerminalClient? _warmClient;
  Timer? _swipeAttachTimer;
  String? _pendingSwipeTabId;
  String? _selectedTabId;
  String? _requiredInitialSessionId;
  String? _requiredInitialConversationId;
  bool _creating = false;
  bool _choosingTab = false;
  int _scopeEpoch = 0;

  MobileAgentOpenScope get _scope => (widget.hostId, widget.workspace.id);

  bool _sameScope(MobileAgentOpenScope scope, int epoch) =>
      mounted && _scope == scope && _scopeEpoch == epoch;
  bool _pinning = false;
  bool _closingTabs = false;
  bool _showingTabActions = false;
  bool _browsingTabs = false;
  bool _panelOpen = false;
  WorkspacePanelPage _panelPage = WorkspacePanelPage.files;
  int _panelFileRevision = 0;
  ModalRoute<dynamic>? _edgeRoute;

  void _openPanel([WorkspacePanelPage? page]) {
    if (!mounted ||
        _closingTabs ||
        _savingEditors.isNotEmpty ||
        ModalRoute.of(context)?.isCurrent == false) {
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

  /// The page behind the chat keeps its size, whatever keyboard is open there.
  bool _chatOpen = false;
  final _chatEntranceKey = GlobalKey();

  /// One button that moves between the bars of the tabs with what it counted.
  Widget _chatEntrance({required bool bar}) => MobileManagementEntrance(
    key: _chatEntranceKey,
    hostId: widget.hostId,
    bar: bar,
    showWorker: _showWorker,
    openWorkspace: () => widget.workspace,
    onOpenChanged: (open) {
      if (mounted) setState(() => _chatOpen = open);
    },
  );

  void _showWorker(MobileWorkerPlace place) {
    if (!mounted || _closingTabs) return;
    final tab = place.tab;
    if (place.workspace.id == widget.workspace.id) {
      if (tab == null) return;
      final tabs = ref
          .read(tabsControllerProvider(widget.hostId, widget.workspace.id))
          .value;
      if (tabs == null || _selectedTab(tabs)?.id != tab.id) {
        _select(tab);
      }
      return;
    }
    final route = mobileWorkerRoute(widget.hostId, place);
    final navigator = Navigator.of(context);
    // Unsaved file edits live only in this page, so it has to stay below.
    unawaited(
      _editorDrafts.isEmpty && _savingEditors.isEmpty
          ? navigator.pushReplacement(route)
          : navigator.push(route),
    );
  }

  final _drafts = <String, TerminalComposeDraft>{};
  final _editorDrafts = <_EditorDraftKey, MobileWorkspaceEditorDraft>{};
  final _savingEditors = <_EditorDraftKey>{};
  bool _showingDraftDialog = false;

  _EditorDraftKey _editorKey(WorkspaceTabSummary tab) => (
    host: widget.hostId,
    workspace: widget.workspace.id,
    tab: tab.id,
    path: _desktopEditorPath(tab) ?? '',
  );

  void _recordEditorDraft(
    _EditorDraftKey key,
    MobileWorkspaceEditorDraft? draft,
  ) {
    if (!mounted) return;
    final hadDraft = _editorDrafts.containsKey(key);
    if (draft == null) {
      _editorDrafts.remove(key);
    } else {
      _editorDrafts[key] = draft;
    }
    if (hadDraft != (draft != null)) setState(() {});
  }

  void _recordEditorSaving(_EditorDraftKey key, bool saving) {
    if (!mounted) return;
    setState(() {
      if (saving) {
        _savingEditors.add(key);
      } else {
        _savingEditors.remove(key);
      }
    });
  }

  Future<void> _showEditorDrafts({bool leaving = false}) async {
    if (!mounted || _showingDraftDialog) return;
    if (_savingEditors.isNotEmpty) {
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(
          content: MobileText('Wait for the file save to finish.'),
        ),
      );
      return;
    }
    _showingDraftDialog = true;
    try {
      final drafts = _editorDrafts.entries.toList();
      final discard = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: MobileText(
            leaving ? 'Leave with unsaved files?' : 'Unsaved file edits',
          ),
          content: SizedBox(
            width: 360,
            child: SingleChildScrollView(
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Text(
                    leaving
                        ? 'Discard all unsaved file edits when leaving this workspace. You can copy them first.'
                        : 'Drafts stay in memory while this workspace screen is open. Copy a draft if its desktop tab was closed or retargeted.',
                  ),
                  for (final entry in drafts)
                    ListTile(
                      title: Text(entry.key.path),
                      subtitle: Text(entry.key.workspace),
                      trailing: IconButton(
                        tooltip: mobileText(context, 'Copy draft'),
                        icon: const Icon(Icons.copy),
                        onPressed: () async {
                          await Clipboard.setData(
                            ClipboardData(text: entry.value.value.text),
                          );
                          if (context.mounted) {
                            ScaffoldMessenger.of(context).showSnackBar(
                              const SnackBar(
                                content: MobileText('Draft copied'),
                              ),
                            );
                          }
                        },
                      ),
                    ),
                ],
              ),
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: MobileText(leaving ? 'Keep editing' : 'Close'),
            ),
            if (leaving)
              FilledButton(
                onPressed: () => Navigator.pop(context, true),
                child: const MobileText('Discard & leave'),
              ),
          ],
        ),
      );
      if (leaving &&
          discard == true &&
          mounted &&
          _savingEditors.isEmpty &&
          ModalRoute.of(context)?.isCurrent == true) {
        setState(() => _editorDrafts.clear());
        Navigator.of(context).pop();
      }
    } finally {
      _showingDraftDialog = false;
    }
  }

  late final MobileTerminalReplayCache _replayCache;
  late final WorkspaceTabVisitCache _visits;
  WorkspaceTabSelection? _rememberedSelection;
  (String, String, String) _cacheKey(String tabId) =>
      (widget.hostId, widget.workspace.id, tabId);

  Widget _terminalTab(
    WorkspaceTabSummary tab, {
    required bool active,
    required MobileTerminalClient? client,
    bool deferAttachment = false,
    ValueChanged<int>? onSwipe,
  }) {
    final scope = _scope;
    final epoch = _scopeEpoch;
    final tabsProvider = tabsControllerProvider(scope.$1, scope.$2);
    return AgentTurnReadReceipt(
      key: ValueKey((scope, tab.id)),
      hostId: scope.$1,
      tabId: tab.id,
      active: active,
      child: MobileAgentLinkNotice(
        hostId: scope.$1,
        tabId: tab.id,
        active: active,
        child: TerminalTabView(
          key: ValueKey((scope, tab.id)),
          hostId: scope.$1,
          workspaceId: tab.workspaceId,
          tabId: tab.id,
          expectedSessionId: tab.terminalSessionId,
          active: active,
          deferAttachment: deferAttachment,
          chatEntrance: _chatEntrance,
          onSwipeTab: onSwipe,
          replayCache: _replayCache,
          replayCacheKey: _cacheKey(tab.id),
          onEvictWarm: () {
            if (!_sameScope(scope, epoch) ||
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
      ),
    );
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

  void _select(WorkspaceTabSummary tab, {bool fromSwipe = false}) {
    if (!mounted ||
        _closingTabs ||
        _savingEditors.isNotEmpty ||
        ModalRoute.of(context)?.isCurrent == false) {
      return;
    }
    final tabs = ref
        .read(tabsControllerProvider(widget.hostId, widget.workspace.id))
        .value;
    final selected = tabs == null ? null : _selectedTab(tabs);
    FocusManager.instance.primaryFocus?.unfocus();
    final defer =
        tab.isTerminal &&
        fromSwipe &&
        selected?.id != tab.id &&
        !_warmTabs.containsKey(tab.id);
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
    final ordered = _orderedTabs(tabs).where(_canOpenTab).toList();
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
    ref
        .read(lastOpenedLocationCoordinatorProvider)
        .recordWorkspace(
          hostId: widget.hostId,
          workspaceId: widget.workspace.id,
          tabId: widget.initialTabId,
        );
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
      _warmTabs.clear();
      _warmClient = null;
      _cancelPendingSwipeAttach();
      _restoreSelection();
      ref
          .read(lastOpenedLocationCoordinatorProvider)
          .recordWorkspace(
            hostId: widget.hostId,
            workspaceId: widget.workspace.id,
            tabId: widget.initialTabId,
          );
      _creating = false;
      _choosingTab = false;
      _pinning = false;
      _closingTabs = false;
      _showingTabActions = false;
      _browsingTabs = false;
      _panelOpen = false;
      _panelPage = WorkspacePanelPage.files;
      _panelFileRevision = 0;
      _drafts.clear();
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

  Future<MobileAgentTerminalCatalog?> _loadAgentCatalog(
    MobileAgentOpenScope scope,
    int epoch,
  ) async {
    if (!_sameScope(scope, epoch)) {
      throw StateError('Workspace changed.');
    }
    final client = await ref.read(workspaceClientProvider(scope.$1).future);
    if (!_sameScope(scope, epoch)) {
      throw StateError('Workspace changed.');
    }
    if (client is! MobileAgentTerminalClient ||
        !(client as MobileAgentTerminalClient).supportsAgentTerminals) {
      return null;
    }
    final catalog = await (client as MobileAgentTerminalClient)
        .listAgentTerminalChoices();
    if (!_sameScope(scope, epoch)) {
      throw StateError('Workspace changed.');
    }
    return catalog;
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
    if (_closingTabs ||
        _creating ||
        _choosingTab ||
        !mounted ||
        _savingEditors.isNotEmpty) {
      return;
    }
    final scope = _scope;
    final epoch = _scopeEpoch;
    final registry = ref.read(mobilePendingAgentOpensProvider);
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() => _choosingTab = true);
    try {
      final observed = await registry.restore(scope);
      if (!mounted ||
          !_sameScope(scope, epoch) ||
          ModalRoute.of(context)?.isCurrent == false) {
        return;
      }
      if (observed?.running == true) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: MobileText('Agent open is already in progress.'),
          ),
        );
        return;
      }
      final selection = await showMobileNewTabSheet(
        context,
        loadCatalog: () => _loadAgentCatalog(scope, epoch),
        pendingAgent: observed?.choice,
        loadReceipt: observed == null
            ? null
            : () async {
                if (!_sameScope(scope, epoch)) return null;
                final controller = ref.read(
                  tabsControllerProvider(scope.$1, scope.$2).notifier,
                );
                final tab = await controller.findExistingAgentTab(
                  observed.choice,
                  observed.mutationId,
                );
                return _sameScope(scope, epoch) ? tab : null;
              },
        isScopeCurrent: () => _sameScope(scope, epoch),
      );
      if (selection == null ||
          !mounted ||
          !_sameScope(scope, epoch) ||
          ModalRoute.of(context)?.isCurrent == false) {
        return;
      }
      if (selection.action == MobileNewTabAction.discard) {
        final confirmed = await showDialog<bool>(
          context: context,
          builder: (context) => AlertDialog(
            title: const MobileText('Discard pending request?'),
            content: const MobileText(
              'This does not close any Agent the Host may already have opened. Check the existing tabs before starting a new Agent.',
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.of(context).pop(false),
                child: const MobileText('Cancel'),
              ),
              TextButton(
                onPressed: () => Navigator.of(context).pop(true),
                child: const MobileText('Discard'),
              ),
            ],
          ),
        );
        if (_sameScope(scope, epoch) && confirmed == true && observed != null) {
          await registry.discard(scope, observed);
        }
        return;
      }
      // The menu may have been open while another route started an Agent.
      // Never overwrite or replay a different unresolved launch.
      if (!identical(registry.pending(scope), observed)) return;
      if (selection.action == MobileNewTabAction.retry &&
          observed?.restored == true) {
        final confirmed = await showDialog<bool>(
          context: context,
          builder: (context) => AlertDialog(
            title: const MobileText('Retry unconfirmed Agent open?'),
            content: const MobileText(
              'The original Host receipt may have expired or been removed. Retrying can create another Agent if the old receipt is gone. Check existing tabs first.',
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.of(context).pop(false),
                child: const MobileText('Cancel'),
              ),
              TextButton(
                onPressed: () => Navigator.of(context).pop(true),
                child: const MobileText('Retry'),
              ),
            ],
          ),
        );
        if (!mounted ||
            !_sameScope(scope, epoch) ||
            confirmed != true ||
            !identical(registry.pending(scope), observed)) {
          return;
        }
      }
      final controller = ref.read(
        tabsControllerProvider(scope.$1, scope.$2).notifier,
      );
      setState(() {
        _choosingTab = false;
        _creating = true;
      });
      final String tabId;
      if (selection.action == MobileNewTabAction.terminal) {
        if (observed != null) return;
        tabId = await controller.createTerminalTab();
      } else {
        final recovering = selection.action == MobileNewTabAction.recover;
        final retry =
            recovering || selection.action == MobileNewTabAction.retry;
        final pending = retry
            ? observed
            : MobilePendingAgentOpen(selection.agent!, _newAgentMutationId());
        if (pending == null ||
            !await registry.begin(scope, pending, retry: retry)) {
          return;
        }
        var confirmed = false;
        try {
          if (!_sameScope(scope, epoch)) return;
          if (recovering) {
            final existing = await controller.findExistingAgentTab(
              pending.choice,
              pending.mutationId,
            );
            if (existing == null) {
              throw StateError('Original Agent tab is no longer confirmed.');
            }
            tabId = existing;
            if (_sameScope(scope, epoch)) {
              ref.invalidate(tabsControllerProvider(scope.$1, scope.$2));
            }
          } else {
            tabId = await controller.createAgentTab(
              pending.choice,
              pending.mutationId,
            );
          }
          confirmed = true;
        } finally {
          await registry.finish(scope, pending, confirmed: confirmed);
        }
      }
      if (mounted &&
          _sameScope(scope, epoch) &&
          ModalRoute.of(context)?.isCurrent != false) {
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
      if (mounted &&
          _sameScope(scope, epoch) &&
          ModalRoute.of(context)?.isCurrent != false) {
        final pending = registry.pending(scope);
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: Text(
              pending == null
                  ? 'Could not create tab. Check the Host connection and local recovery storage.'
                  : 'Agent open not confirmed. Retry the same request.',
            ),
            action: pending == null
                ? null
                : SnackBarAction(
                    label: mobileText(context, 'Review'),
                    onPressed: () {
                      if (_sameScope(scope, epoch)) unawaited(_createTab());
                    },
                  ),
          ),
        );
      }
    } finally {
      if (_sameScope(scope, epoch)) {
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
        title: mobileText(context, 'Rename Tab'),
        labelText: mobileText(context, 'Tab Title'),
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

  bool get _supportsContext {
    final client = ref.read(workspaceClientProvider(widget.hostId)).value;
    return client is MobileAgentContextClient &&
        (client as MobileAgentContextClient).supportsAgentContext;
  }

  Future<void> _browseWorkspaceTabs() async {
    _openPanel(WorkspacePanelPage.tabs);
  }

  Future<void> _choosePanelTab(MobileTabNavigatorSelection selection) async {
    if (_browsingTabs ||
        !_panelOpen ||
        _showingTabActions ||
        _closingTabs ||
        _savingEditors.isNotEmpty ||
        !mounted) {
      return;
    }
    final scope = _scope;
    final epoch = _scopeEpoch;
    final provider = tabsControllerProvider(scope.$1, scope.$2);
    _browsingTabs = true;
    try {
      if (!mounted ||
          !_sameScope(scope, epoch) ||
          ModalRoute.of(context)?.isCurrent != true) {
        return;
      }
      final current = ref.read(provider);
      final matches = current.value
          ?.where((tab) => _sameTabIdentity(selection.tab, tab))
          .toList();
      if (current is! AsyncData<List<WorkspaceTabSummary>> ||
          matches == null ||
          matches.length != 1) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: MobileText('Tab changed. Open the list again.'),
          ),
        );
        return;
      }
      final tab = matches.single;
      _closePanel();
      if (selection.actions) {
        final client = ref.read(workspaceClientProvider(scope.$1)).value;
        await _showTabActions(
          tab,
          canRename: client?.supportsTabRename == true,
          canGenerateTitle:
              client is MobileAgentTitleClient &&
              (client as MobileAgentTitleClient).supportsAgentTitles,
          canUseAutomaticTitle:
              client is MobileAutomaticTabTitleClient &&
              (client as MobileAutomaticTabTitleClient)
                  .supportsAutomaticTabTitle,
          canPin:
              client is MobileObservedTabPinClient &&
              (client as MobileObservedTabPinClient).supportsTabPin,
        );
      } else if (_canOpenTab(tab)) {
        _select(tab);
      }
    } finally {
      if (_sameScope(scope, epoch)) _browsingTabs = false;
    }
  }

  bool _sameTabIdentity(
    WorkspaceTabSummary first,
    WorkspaceTabSummary second,
  ) =>
      first.id == second.id &&
      first.workspaceId == second.workspaceId &&
      first.kind == second.kind &&
      first.terminalSessionId == second.terminalSessionId &&
      first.payload['filePath'] == second.payload['filePath'] &&
      first.payload['agentTitleConversationId'] ==
          second.payload['agentTitleConversationId'] &&
      first.hasTransferEvidence == second.hasTransferEvidence &&
      first.observedTransferMutationId == second.observedTransferMutationId &&
      !second.hasMalformedTransferEvidence;

  Set<String> _protectedTabIds() => {
    for (final entry in _drafts.entries)
      if (entry.value.value.text.isNotEmpty ||
          entry.value.sending ||
          entry.value.unconfirmed)
        entry.key,
    for (final key in _editorDrafts.keys)
      if (key.host == widget.hostId && key.workspace == widget.workspace.id)
        key.tab,
    for (final key in _savingEditors)
      if (key.host == widget.hostId && key.workspace == widget.workspace.id)
        key.tab,
  };

  Future<void> _showTabActions(
    WorkspaceTabSummary tab, {
    required bool canRename,
    required bool canGenerateTitle,
    required bool canUseAutomaticTitle,
    required bool canPin,
  }) async {
    if (_closingTabs || _showingTabActions || _savingEditors.isNotEmpty) return;
    final scope = _scope;
    final epoch = _scopeEpoch;
    final currentTabs = ref.read(tabsControllerProvider(scope.$1, scope.$2));
    final client = ref.read(workspaceClientProvider(scope.$1)).value;
    final ordered = _orderedTabs(
      currentTabs.value ?? const <WorkspaceTabSummary>[],
    );
    final protected = _protectedTabIds();
    MobileTabClosePlan? plan(MobileTabCloseScope mode) =>
        currentTabs is AsyncData<List<WorkspaceTabSummary>> &&
            client is MobileObservedTabRemoval
        ? planMobileTabClose(
            orderedTabs: ordered,
            anchorId: tab.id,
            workspaceId: scope.$2,
            scope: mode,
            protectedIds: protected,
          )
        : null;
    final others = plan(MobileTabCloseScope.others);
    final right = plan(MobileTabCloseScope.right);
    _showingTabActions = true;
    String? action;
    try {
      action = await showModalBottomSheet<String>(
        context: context,
        useSafeArea: true,
        isScrollControlled: true,
        showDragHandle: true,
        builder: (context) => SafeArea(
          top: false,
          child: ConstrainedBox(
            constraints: BoxConstraints(
              maxHeight: MediaQuery.sizeOf(context).height * .78,
            ),
            child: ListView(
              shrinkWrap: true,
              children: <Widget>[
                ListTile(
                  title: Text(
                    tab.displayTitle,
                    maxLines: 3,
                    overflow: TextOverflow.ellipsis,
                    style: Theme.of(context).textTheme.titleMedium,
                  ),
                ),
                ListTile(
                  leading: const Icon(Icons.copy),
                  title: const MobileText('Copy tab title'),
                  onTap: () => Navigator.of(context).pop('copyTitle'),
                ),
                if (tab.payload['filePath'] is String)
                  ListTile(
                    leading: const Icon(Icons.copy_all),
                    title: const MobileText('Copy file path'),
                    onTap: () => Navigator.of(context).pop('copyPath'),
                  ),
                if (tab.contextOwner != null && _supportsContext)
                  ListTile(
                    leading: const Icon(Icons.summarize_outlined),
                    title: const MobileText('View Agent Context'),
                    onTap: () => Navigator.of(context).pop('context'),
                  ),
                if (canPin && tab.canPin)
                  ListTile(
                    leading: Icon(
                      tab.isPinned ? Icons.push_pin : Icons.push_pin_outlined,
                    ),
                    title: MobileText(tab.isPinned ? 'Unpin Tab' : 'Pin Tab'),
                    enabled: !_pinning,
                    onTap: () => Navigator.of(context).pop('pin'),
                  ),
                if (canRename)
                  ListTile(
                    leading: const Icon(Icons.edit_outlined),
                    title: const MobileText('Rename Tab'),
                    onTap: () => Navigator.of(context).pop('rename'),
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
                    onTap: () => Navigator.of(context).pop('generateTitle'),
                  ),
                if (canUseAutomaticTitle && tab.isNamedByUser)
                  ListTile(
                    leading: const Icon(Icons.restart_alt),
                    title: const MobileText('Use Automatic Title'),
                    onTap: () => Navigator.of(context).pop('useAutomaticTitle'),
                  ),
                if (tab.isTerminal)
                  MobileAgentLinkTile(hostId: widget.hostId, tabId: tab.id),
                ListTile(
                  leading: const Icon(Icons.close),
                  title: const MobileText('Close Tab'),
                  onTap: () => Navigator.of(context).pop('close'),
                ),
                if (others != null && others.targets.isNotEmpty)
                  ListTile(
                    leading: const Icon(Icons.tab_unselected),
                    title: const MobileText('Close Others'),
                    subtitle: Text(
                      mobileText(context, '{count} eligible · {kept} kept', {
                        'count': others.targets.length,
                        'kept': others.skipped,
                      }),
                    ),
                    onTap: () => Navigator.of(context).pop('closeOthers'),
                  ),
                if (right != null && right.targets.isNotEmpty)
                  ListTile(
                    leading: const Icon(Icons.tab),
                    title: const MobileText('Close Tabs to the Right'),
                    subtitle: Text(
                      mobileText(context, '{count} eligible · {kept} kept', {
                        'count': right.targets.length,
                        'kept': right.skipped,
                      }),
                    ),
                    onTap: () => Navigator.of(context).pop('closeRight'),
                  ),
              ],
            ),
          ),
        ),
      );
    } finally {
      if (_sameScope(scope, epoch)) _showingTabActions = false;
    }
    if (!mounted ||
        !_sameScope(scope, epoch) ||
        ModalRoute.of(context)?.isCurrent != true) {
      return;
    }
    if (action == 'closeOthers' && others != null) {
      await _closeReviewedTabs(others);
      return;
    }
    if (action == 'closeRight' && right != null) {
      await _closeReviewedTabs(right);
      return;
    }
    if (action == 'copyTitle' || action == 'copyPath') {
      final value = action == 'copyTitle'
          ? tab.displayTitle
          : tab.payload['filePath'];
      if (value is String) {
        try {
          await Clipboard.setData(ClipboardData(text: value));
          if (mounted && _sameScope(scope, epoch)) {
            ScaffoldMessenger.of(context)
                .showSnackBar(const SnackBar(content: MobileText('Copied')));
          }
        } on Object {
          if (mounted && _sameScope(scope, epoch)) {
            ScaffoldMessenger.of(context).showSnackBar(
              const SnackBar(content: MobileText('Could not copy')),
            );
          }
        }
      }
      return;
    }
    if (!mounted || !_sameScope(scope, epoch)) return;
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
            SnackBar(
              content: MobileText(
                'Could not generate title: {error}',
                values: {'error': error},
              ),
            ),
          );
        }
      }
    } else if (action == 'useAutomaticTitle') {
      final messenger = ScaffoldMessenger.of(context);
      try {
        await ref
            .read(
              tabsControllerProvider(
                widget.hostId,
                widget.workspace.id,
              ).notifier,
            )
            .useAutomaticTitle(tab);
      } on Object catch (error, stackTrace) {
        _logger.warning('Could not change the tab title.', error, stackTrace);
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
    if (action == 'rename') await _renameTab(tab);
    if (action == 'close') await _closeTab(tab);
  }

  bool _canOpenTab(WorkspaceTabSummary tab) {
    if (tab.workspaceId != widget.workspace.id) return false;
    if (tab.isTerminal || tab.kind == 'webPreview') return true;
    final client = ref.read(workspaceClientProvider(widget.hostId)).value;
    if (tab.kind == 'editor' && _editorDrafts.containsKey(_editorKey(tab))) {
      return true;
    }
    if (client is! MobileCodexWorkspaceClient) return false;
    final files = client as MobileCodexWorkspaceClient;
    return switch (tab.kind) {
      'gitHistory' => files.supportsWorkspaceGitHistory,
      'gitDiff' =>
        files.supportsWorkspaceGitStatus ||
            files.supportsWorkspaceGitCompare ||
            files.supportsCodexWorkspaceFiles,
      'editor' || 'markdownViewer' => files.supportsCodexWorkspaceFiles,
      _ => false,
    };
  }

  Widget _desktopMarkdownTab(WorkspaceTabSummary tab) {
    final path = _desktopEditorPath(tab);
    final fragment = tab.payload['markdownFragment'];
    if (path == null ||
        !isMarkdownWorkspaceFile(path) ||
        (fragment != null && (fragment is! String || fragment.length > 4096))) {
      return const Center(
        child: Padding(
          padding: AleraTokens.contentPadding,
          child: MobileText(
            'Invalid or unsupported Markdown tab.',
            textAlign: TextAlign.center,
          ),
        ),
      );
    }
    return WorkspaceFileViewerScreen(
      key: ValueKey((_scope, tab.id, path, fragment)),
      hostId: widget.hostId,
      workspaceId: tab.workspaceId,
      relativePath: path,
      embedded: true,
      markdownTab: true,
      markdownFragment: fragment as String?,
    );
  }

  WorkspaceTabSummary? _selectedTab(List<WorkspaceTabSummary> tabs) {
    final supported = tabs.where(_canOpenTab).toList();
    if (supported.isEmpty) {
      return null;
    }
    for (final tab in supported) {
      if (tab.id == _selectedTabId &&
          tab.workspaceId == widget.workspace.id &&
          (_requiredInitialSessionId == null ||
              (tab.isTerminal &&
                  tab.terminalSessionId == _requiredInitialSessionId)) &&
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
    // Preserve the previous default Terminal when its workspace also exposes
    // a graph; a graph-only workspace can still open without starting a PTY.
    return supported.where((tab) => tab.isTerminal).firstOrNull ??
        supported.first;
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
      _drafts.removeWhere(
        (id, _) =>
            current[id]?.workspaceId != scope.$2 ||
            before.any(
              (tab) =>
                  tab.id == id &&
                  current[id]?.terminalSessionId != tab.terminalSessionId,
            ),
      );
      _replayCache.invalidateTabs([
        for (final tab in before)
          if (current[tab.id] == null ||
              current[tab.id]!.workspaceId != tab.workspaceId ||
              current[tab.id]!.terminalSessionId != tab.terminalSessionId)
            _cacheKey(tab.id),
      ]);
    });
    final tabs = ref.watch(tabsProvider);
    final titleClient = ref.watch(workspaceClientProvider(widget.hostId)).value;
    final clientState = ref.watch(terminalClientProvider(widget.hostId));
    final liveTabs = tabs.value
        ?.where((tab) => tab.workspaceId == scope.$2)
        .toList();
    final selectedTab = liveTabs == null ? null : _selectedTab(liveTabs);
    final client = clientState is AsyncData && !clientState.isLoading
        ? clientState.value
        : null;
    // A dead socket stays AsyncError until the foreground retry opens the
    // replacement. Clearing the warm set there detaches every hidden
    // terminal, so the next visit has to start and replay from scratch.
    final replacingHost =
        _warmClient != null &&
        switch (clientState) {
          AsyncLoading() => true,
          AsyncError(:final error) => isRetryableHostFailure(error),
          AsyncData() =>
            clientState.isLoading || !identical(clientState.value, _warmClient),
        };
    if (client == null) {
      if (!replacingHost) {
        _warmTabs.clear();
        _warmClient = null;
      }
    } else {
      _warmClient ??= client;
    }
    final terminalTabs = {
      for (final tab in liveTabs ?? const <WorkspaceTabSummary>[])
        if (tab.isTerminal) tab.id: tab,
    };
    // Never retain two views of one PTY (for example a transferred Tab).
    final sessionCounts = <String, int>{};
    for (final tab in terminalTabs.values) {
      sessionCounts.update(
        tab.terminalSessionId,
        (count) => count + 1,
        ifAbsent: () => 1,
      );
    }
    bool eligible(
      WorkspaceTabSummary tab,
      AsyncValue<TerminalTabSession> state,
    ) {
      final session = state.value;
      return client != null &&
          state is AsyncData &&
          !state.isLoading &&
          session != null &&
          session.running &&
          session.sessionId == tab.terminalSessionId &&
          sessionCounts[session.sessionId] == 1 &&
          identical(session.replaySource, client);
    }

    bool retainsWarmFrame(
      WorkspaceTabSummary tab,
      AsyncValue<TerminalTabSession> state,
    ) {
      if (eligible(tab, state)) return true;
      final session = state.value;
      final source = session?.replaySource;
      return replacingHost &&
          state is AsyncData &&
          !state.isLoading &&
          session != null &&
          session.running &&
          session.sessionId == tab.terminalSessionId &&
          sessionCounts[session.sessionId] == 1 &&
          source != null &&
          identical(source, _warmClient);
    }

    // The tab list reloads with the new socket. An empty in-flight value is
    // not proof that the warm terminals were closed.
    if (liveTabs != null) {
      _warmTabs.removeWhere(
        (id, sessionId) =>
            terminalTabs[id]?.terminalSessionId != sessionId ||
            sessionCounts[sessionId] != 1,
      );
      for (final id in _warmTabs.keys.toList()) {
        if (id == selectedTab?.id) continue;
        final tab = terminalTabs[id]!;
        final state = ref.read(terminalSessionControllerProvider(scope.$1, id));
        if (!retainsWarmFrame(tab, state)) _warmTabs.remove(id);
      }
      if (client != null &&
          _warmClient != null &&
          !identical(_warmClient, client)) {
        final previous = _warmClient;
        final pending = _warmTabs.keys.any((id) {
          final source = ref
              .read(terminalSessionControllerProvider(scope.$1, id))
              .asData
              ?.value
              .replaySource;
          return identical(source, previous);
        });
        if (!pending) _warmClient = client;
      }
    }
    if (tabs is AsyncData &&
        !tabs.isLoading &&
        selectedTab != null &&
        client != null &&
        ModalRoute.of(context)?.isCurrent != false) {
      _visits.rememberSelection(scope, selectedTab);
      ref
          .read(lastOpenedLocationCoordinatorProvider)
          .recordWorkspace(
            hostId: scope.$1,
            workspaceId: scope.$2,
            tabId: selectedTab.id,
          );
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
        selectedTab != null &&
        _pendingSwipeTabId == selectedTab.id &&
        !_warmTabs.containsKey(selectedTab.id);
    final ordered = liveTabs == null
        ? const <WorkspaceTabSummary>[]
        : _orderedTabs(liveTabs).where(_canOpenTab).toList();
    final selectableCount = ordered.length;
    final selectedIndex = ordered.indexWhere(
      (tab) => tab.id == selectedTab?.id,
    );
    final canSwipe =
        selectedTab != null &&
        selectedIndex >= 0 &&
        selectableCount > 1 &&
        !_creating &&
        !_choosingTab &&
        !_closingTabs &&
        _savingEditors.isEmpty;
    final ValueChanged<int>? onSwipe = canSwipe
        ? (direction) => _swipeTab(selectedTab.id, direction)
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
    final canRename =
        ref
            .watch(workspaceClientProvider(widget.hostId))
            .value
            ?.supportsTabRename ==
        true;
    if (selectedTab case final WorkspaceTabSummary tab
        when tab.isTerminal && !deferAttachment) {
      final session = ref.watch(
        terminalSessionControllerProvider(widget.hostId, tab.id),
      );
      _warmTabs.remove(tab.id);
      if (eligible(tab, session)) {
        _warmTabs[tab.id] = tab.terminalSessionId;
        while (_warmTabs.length > _warmTabLimit) {
          _warmTabs.remove(_warmTabs.keys.first);
        }
      }
      // The desktop taking the viewport back sends this phone to the
      // workspace list; re-entering the tab simply claims again.
      ref.listen(terminalSessionControllerProvider(widget.hostId, tab.id), (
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
          if (!_closingTabs &&
              !_browsingTabs &&
              !_showingTabActions &&
              ModalRoute.of(context)?.isCurrent == true) {
            unawaited(Navigator.of(context).maybePop());
          }
        }
      });
    }
    // A tab that is still attaching has not entered the LRU yet.
    // Keep the hidden-view cap anyway.
    while (_warmTabs.length - (_warmTabs.containsKey(selectedTab?.id) ? 1 : 0) >
        _warmTabLimit - 1) {
      final oldest = _warmTabs.keys.firstWhere((id) => id != selectedTab?.id);
      _warmTabs.remove(oldest);
    }
    return PopScope(
      canPop:
          !_panelOpen &&
          !_closingTabs &&
          _editorDrafts.isEmpty &&
          _savingEditors.isEmpty,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop && mounted && !_closingTabs) {
          if (_panelOpen) {
            _closePanel();
          } else if (_editorDrafts.isNotEmpty || _savingEditors.isNotEmpty) {
            unawaited(_showEditorDrafts(leaving: true));
          }
        }
      },
      child: Stack(
        fit: StackFit.expand,
        children: [
          AbsorbPointer(
            absorbing: _closingTabs || _panelOpen,
            child: Scaffold(
              resizeToAvoidBottomInset: !_panelOpen && !_chatOpen,
              // A Terminal has it in its own bar. A keyboard covers this one.
              bottomNavigationBar: selectedTab?.isTerminal == true
                  ? null
                  : _chatEntrance(bar: true),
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
                  child: (tabs.value?.length ?? 0) > 1
                      ? Tooltip(
                          message: mobileText(context, 'All workspace tabs'),
                          child: InkWell(
                            onTap: _closingTabs || _savingEditors.isNotEmpty
                                ? null
                                : () => unawaited(_browseWorkspaceTabs()),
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
                                    mainAxisSize: MainAxisSize.min,
                                    children: [
                                      const Icon(
                                        Icons.list_alt_outlined,
                                        size: 18,
                                      ),
                                      const SizedBox(width: 4),
                                      Flexible(
                                        child: Text(
                                          widget.workspace.name,
                                          overflow: TextOverflow.ellipsis,
                                        ),
                                      ),
                                      if (canSwipe &&
                                          constraints.maxWidth >= 110) ...[
                                        const SizedBox(width: 4),
                                        Text(
                                          '${selectedIndex + 1}/$selectableCount',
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
                        )
                      : Tooltip(
                          message: canSwipe
                              ? 'Swipe left or right to switch tabs'
                              : widget.workspace.name,
                          child: Row(
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              Flexible(
                                child: Text(
                                  widget.workspace.name,
                                  overflow: .ellipsis,
                                ),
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
                  if (_editorDrafts.isNotEmpty)
                    IconButton(
                      tooltip: mobileText(context, 'Unsaved file edits'),
                      icon: const Icon(Icons.edit_note),
                      onPressed: _savingEditors.isEmpty
                          ? () => unawaited(_showEditorDrafts())
                          : null,
                    ),
                  IconButton(
                    tooltip: mobileText(context, 'Open workspace panel'),
                    icon: const Icon(Icons.view_sidebar_outlined),
                    onPressed: _closingTabs || _savingEditors.isNotEmpty
                        ? null
                        : () => _openPanel(),
                  ),
                ],
                bottom: displayedTabs?.isNotEmpty == true
                    ? PreferredSize(
                        preferredSize: const .fromHeight(
                          AleraTokens.tabStripHeight,
                        ),
                        child: _TabStrip(
                          key: ValueKey(scope),
                          tabs: displayedTabs!,
                          readOnly: liveTabs == null,
                          selectedTabId: (selectedTab ?? cachedSelected)?.id,
                          creating:
                              _closingTabs ||
                              _creating ||
                              _savingEditors.isNotEmpty,
                          presenceByTabId: liveTabs == null
                              ? const {}
                              : _presenceByTabId(),
                          dirtyTabIds: {
                            for (final tab in displayedTabs)
                              if (tab.kind == 'editor' &&
                                  _editorDrafts.containsKey(_editorKey(tab)))
                                tab.id,
                          },
                          canOpenTab: _canOpenTab,
                          onSelect: _select,
                          onClose: _closeTab,
                          onActions: (tab) => _showTabActions(
                            tab,
                            canRename: canRename,
                            canGenerateTitle: canGenerateTitle,
                            canUseAutomaticTitle: canUseAutomaticTitle,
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
                  child: Stack(
                    fit: StackFit.expand,
                    children: [
                      for (final id in _warmTabs.keys)
                        if (id != selectedTab?.id)
                          WarmWorkspaceTabSlot(
                            key: ValueKey<Object>((scope, id)),
                            active: false,
                            child: _terminalTab(
                              terminalTabs[id]!,
                              active: false,
                              client: client,
                            ),
                          ),
                      WarmWorkspaceTabSlot(
                        key: ValueKey<Object>((scope, selectedTab?.id)),
                        active: true,
                        child: switch (tabs) {
                          AsyncValue(value: final tabList?) =>
                            switch (selectedTab) {
                              final WorkspaceTabSummary tab
                                  when tab.kind == 'gitHistory' =>
                                _DesktopGitHistoryTab(
                                  key: ValueKey((
                                    scope,
                                    tab.id,
                                    tab.payload['gitDiffRoot'],
                                    tab.payload['gitHistoryFilePath'],
                                    tab.payload['gitHistoryAllBranches'],
                                    tab.payload['gitHistoryFavoritesOnly'],
                                    tab.payload['gitHistorySelectedRef'],
                                    tab.payload['gitHistoryMergedBranchVisibility'],
                                  )),
                                  hostId: widget.hostId,
                                  workspace: widget.workspace,
                                  tab: tab,
                                ),
                              final WorkspaceTabSummary tab
                                  when tab.kind == 'gitDiff' =>
                                _DesktopGitDiffTab(
                                  key: ValueKey((
                                    scope,
                                    tab.id,
                                    tab.payload['gitDiffRoot'],
                                    tab.payload['gitDiffSource'],
                                    tab.payload['gitDiffScope'],
                                    tab.payload['gitDiffArea'],
                                    tab.payload['filePath'],
                                    tab.payload['gitDiffOldPath'],
                                    tab.payload['gitDiffCommitOid'],
                                    tab.payload['gitDiffParentOid'],
                                    tab.payload['gitBranchCompareMode'],
                                    tab.payload['gitDiffPullRequestNumber'],
                                    tab.payload['gitDiffHostedReviewRetentionId'],
                                  )),
                                  hostId: widget.hostId,
                                  workspaceId: tab.workspaceId,
                                  tab: tab,
                                  editTargetBlocked: (path) {
                                    final target = path.toLowerCase();
                                    return !mounted ||
                                        !_sameScope(scope, epoch) ||
                                        [
                                          ..._editorDrafts.keys,
                                          ..._savingEditors,
                                        ].any(
                                          (key) =>
                                              key.host == scope.$1 &&
                                              key.workspace == scope.$2 &&
                                              key.path.toLowerCase() == target,
                                        );
                                  },
                                ),
                              final WorkspaceTabSummary tab
                                  when tab.kind == 'webPreview' =>
                                DesktopWebPreviewNotice(
                                  key: ValueKey((scope, tab.id)),
                                  title: tab.title,
                                ),
                              final WorkspaceTabSummary tab
                                  when tab.kind == 'markdownViewer' =>
                                _desktopMarkdownTab(tab),
                              final WorkspaceTabSummary tab
                                  when tab.kind == 'editor' =>
                                _DesktopEditorTab(
                                  key: ValueKey((
                                    scope,
                                    tab.id,
                                    _desktopEditorPath(tab),
                                  )),
                                  hostId: widget.hostId,
                                  workspaceId: tab.workspaceId,
                                  path: _desktopEditorPath(tab),
                                  draft: _editorDrafts[_editorKey(tab)],
                                  navigationTargetBlocked: (path) {
                                    final target = path.toLowerCase();
                                    return !mounted ||
                                        !_sameScope(scope, epoch) ||
                                        [
                                          ..._editorDrafts.keys,
                                          ..._savingEditors,
                                        ].any(
                                          (key) =>
                                              key.host == scope.$1 &&
                                              key.workspace == scope.$2 &&
                                              key.path.toLowerCase() == target,
                                        );
                                  },
                                  onDraftChanged: (draft) =>
                                      _recordEditorDraft((
                                        host: scope.$1,
                                        workspace: scope.$2,
                                        tab: tab.id,
                                        path: _desktopEditorPath(tab) ?? '',
                                      ), draft),
                                  onSavingChanged: (saving) =>
                                      _recordEditorSaving((
                                        host: scope.$1,
                                        workspace: scope.$2,
                                        tab: tab.id,
                                        path: _desktopEditorPath(tab) ?? '',
                                      ), saving),
                                ),
                              final WorkspaceTabSummary tab => _terminalTab(
                                tab,
                                active: true,
                                client: client,
                                deferAttachment: deferAttachment,
                                onSwipe: onSwipe,
                              ),
                              null => _EmptyTabs(
                                creating: _creating,
                                onNewTab: () => unawaited(_createTab()),
                                targetUnavailable:
                                    tabList.isNotEmpty &&
                                    !widget.selectFallbackTab,
                              ),
                            },
                          AsyncError(:final error) => Center(
                            child: Padding(
                              padding: AleraTokens.contentPadding,
                              child: MobileText(
                                error.toString(),
                                textAlign: .center,
                              ),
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
                    ],
                  ),
                ),
              ),
            ),
          ),
          Positioned.fill(
            child: WorkspaceSidePanel(
              key: ValueKey(scope),
              open: _panelOpen,
              enabled: !_closingTabs && _savingEditors.isEmpty,
              page: _panelPage,
              onOpen: () => _openPanel(),
              onClose: _closePanel,
              onPageChanged: (page) {
                if (mounted && _panelOpen && _panelPage != page) {
                  setState(() => _panelPage = page);
                }
              },
              onQuickKeys: selectedTab?.isTerminal != false
                  ? () => Navigator.of(context).push<void>(
                      MaterialPageRoute<void>(
                        builder: (_) => const TerminalKeysSettingsScreen(),
                      ),
                    )
                  : null,
              pageBuilder: (page) {
                final fileClient = titleClient is MobileCodexWorkspaceClient
                    ? titleClient as MobileCodexWorkspaceClient
                    : null;
                return switch (page) {
                  WorkspacePanelPage.files =>
                    fileClient?.supportsWorkspaceDirectoryBrowse == true
                        ? WorkspaceDirectoryBrowserScreen(
                            hostId: widget.hostId,
                            workspaceId: widget.workspace.id,
                            workspaceName: widget.workspace.name,
                            refreshRevision: _panelFileRevision,
                          )
                        : WorkspacePanelNotice(
                            title: mobileText(context, 'Files'),
                            child:
                                fileClient?.supportsCodexWorkspaceFiles == true
                                ? FilledButton.icon(
                                    onPressed: () =>
                                        _openWorkspaceFiles(fileClient!),
                                    icon: const Icon(Icons.folder_open),
                                    label: const MobileText('Browse Files'),
                                  )
                                : const MobileText(
                                    'Workspace files unavailable',
                                  ),
                          ),
                  WorkspacePanelPage.git =>
                    fileClient?.supportsWorkspaceGitStatus == true
                        ? WorkspaceGitStatusScreen(
                            key: ObjectKey(fileClient),
                            hostId: widget.hostId,
                            workspaceId: widget.workspace.id,
                            workspaceName: widget.workspace.name,
                            refreshRevision: _panelFileRevision,
                            editTargetBlocked: (path) {
                              final target = path.toLowerCase();
                              return !mounted ||
                                  !_sameScope(scope, epoch) ||
                                  [
                                    ..._editorDrafts.keys,
                                    ..._savingEditors,
                                  ].any(
                                    (key) =>
                                        key.host == scope.$1 &&
                                        key.workspace == scope.$2 &&
                                        key.path.toLowerCase() == target,
                                  );
                            },
                          )
                        : WorkspacePanelNotice(
                            title: mobileText(context, 'Source Control'),
                            child: const MobileText(
                              'Source control unavailable',
                            ),
                          ),
                  WorkspacePanelPage.search => WorkspacePanelSearch(
                    hostId: widget.hostId,
                    workspaceId: widget.workspace.id,
                    onFilesChanged: () {
                      if (_sameScope(scope, epoch)) {
                        setState(() => _panelFileRevision++);
                      }
                    },
                  ),
                  WorkspacePanelPage.tabs => WorkspaceTabNavigatorScreen(
                    hostId: widget.hostId,
                    workspaceId: widget.workspace.id,
                    workspaceName: widget.workspace.name,
                    selectedTabId: (selectedTab ?? cachedSelected)?.id,
                    canOpen: (tab) =>
                        _sameScope(scope, epoch) && _canOpenTab(tab),
                    protectedIds: _protectedTabIds(),
                    onChoose: (selection) =>
                        unawaited(_choosePanelTab(selection)),
                  ),
                  WorkspacePanelPage.quotas => AgentQuotasPanel(
                    key: ValueKey(widget.hostId),
                    hostId: widget.hostId,
                  ),
                };
              },
            ),
          ),
          if (_closingTabs)
            Positioned.fill(
              child: ColoredBox(
                color: Colors.black54,
                child: Center(
                  child: Card(
                    child: Padding(
                      padding: const EdgeInsets.all(16),
                      child: Row(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          const SizedBox.square(
                            dimension: 20,
                            child: CircularProgressIndicator(strokeWidth: 2),
                          ),
                          const SizedBox(width: 12),
                          const MobileText('Closing reviewed tabs…'),
                        ],
                      ),
                    ),
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }
}
