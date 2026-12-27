import 'dart:async';
import 'dart:io';

import 'package:desktop_drop/desktop_drop.dart';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/design_system/forms/alera_search_focus.dart';
import 'package:alera/src/design_system/forms/alera_search_field.dart';
import 'package:alera/src/design_system/forms/alera_text_actions_scope.dart';
import 'package:alera/src/design_system/icons/alera_file_icon.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera/src/design_system/layout/alera_dialog.dart';
import 'package:alera/src/design_system/layout/alera_horizontal_scroll_view.dart';
import 'package:alera/src/design_system/menus/alera_dropdown_entry.dart';
import 'package:alera/src/design_system/menus/alera_dropdown_submenu_entry.dart';
import 'package:alera/src/design_system/typography/alera_search_highlighted_text.dart';
import 'package:alera/src/design_system/surfaces/hover_container.dart';
import 'package:alera/src/features/external_editor/application/external_editor_providers.dart';
import 'package:alera/src/features/external_editor/domain/external_editor_launcher.dart';
import 'package:alera/src/features/external_editor/domain/external_editor_spec.dart';
import 'package:alera/src/features/external_editor/presentation/external_editor_menu_entries.dart';
import 'package:alera/src/features/ai_dictation/presentation/ai_dictation_field_overlay.dart';
import 'package:alera/src/features/ai_assist/application/ai_assist_providers.dart';
import 'package:alera/src/features/ai_assist/application/ai_assist_service.dart';
import 'package:alera/src/features/ai_assist/domain/ai_assist_settings.dart';
import 'package:alera/src/features/keyboard/domain/key_chord.dart';
import 'package:alera/src/features/projects/application/project_providers.dart';
import 'package:alera/src/features/settings/application/settings_controller.dart';
import 'package:alera/src/features/workbench/application/workspace_git_commit_compare_cache.dart';
import 'package:alera/src/features/workbench/application/workspace_git_history_loader.dart';
import 'package:alera/src/features/workbench/application/workspace_service.dart';
import 'package:alera/src/features/workbench/application/workbench_providers.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/features/workbench/application/windows_file_drag.dart';
import 'package:alera/src/features/workbench/application/git_source_file_interop.dart';
import 'package:alera/src/features/workbench/application/workspace_source_control_controller.dart';
import 'package:alera/src/features/workbench/application/git_change_selection.dart';
import 'package:alera/src/features/workbench/application/workspace_submodule_status_provider.dart';
import 'package:alera/src/features/workbench/domain/workbench_view_prefs.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_source_control_scope.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/features/workbench/domain/workspace_relative_path.dart';
import 'package:alera/src/features/workbench/application/workbench_controller.dart';
import 'package:alera/src/features/workbench/presentation/file_drop_hit_test.dart';
import 'package:alera/src/features/workbench/presentation/terminal_path_drop.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_file_compare.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_ignore.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_history_actions.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_history_graph.dart';
import 'package:alera/src/shared/infra/git/git_commit_ops_models.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:alera/src/shared/infra/git/git_exception.dart';
import 'package:alera/src/shared/infra/git/git_history_graph.dart';
import 'package:alera/src/shared/infra/git/git_providers.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_merge_resolution_dialog.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter/services.dart';
import 'package:path/path.dart' as p;

part 'workspace_git_diff_panel_types.dart';
part 'workspace_git_diff_panel_groups.dart';
part 'workspace_git_diff_panel_grouping_cache.dart';
part 'workspace_git_diff_panel_rows.dart';
part 'workspace_git_diff_panel_amend_dialog.dart';
part 'workspace_git_diff_panel_stash_dialog.dart';
part 'workspace_git_diff_panel_toolbar.dart';
part 'workspace_git_diff_panel_commit_message_field.dart';
part 'workspace_git_diff_panel_tree.dart';
part 'workspace_git_diff_panel_submodules.dart';
part 'workspace_git_history_panel.dart';
part 'workspace_git_history_panel_row.dart';
part 'workspace_git_history_panel_actions.dart';
part 'workspace_git_history_panel_files.dart';
part 'workspace_git_diff_panel_history_lifecycle.dart';
part 'workspace_git_diff_panel_preview_opening.dart';
part 'workspace_git_diff_panel_context_menu.dart';
part 'workspace_git_diff_panel_inline_actions.dart';
part 'workspace_git_diff_panel_navigation.dart';
part 'workspace_git_diff_panel_selection.dart';
part 'workspace_git_diff_panel_file_interop.dart';

class _GitDiffPanelUiState {
  const _GitDiffPanelUiState({
    required this.collapsedSections,
    required this.collapsedTreeNodes,
    required this.expandedSubmodules,
    required this.historyCollapsed,
  });

  final Set<String> collapsedSections;
  final Set<String> collapsedTreeNodes;
  final Set<String> expandedSubmodules;
  final bool historyCollapsed;
}

class const WorkspaceGitDiffPanel({
  super.key,
  required final Workspace workspace,
  required final WorkspaceSourceControlScope sourceControlScope,
  required final GitDiffViewMode viewMode,
  required final ValueChanged<GitDiffViewMode> onViewModeChanged,
  required final GitDiffGroupMode groupMode,
  required final ValueChanged<GitDiffGroupMode> onGroupModeChanged,
  required final OpenGitDiffTabCallback onOpenGitDiff,
  required final OpenGitCommitDiffTabCallback onOpenGitCommitDiff,
  final OpenGitDiffTabCallback? onOpenGitDiffBeside,
  final OpenGitCommitDiffTabCallback? onOpenGitCommitDiffBeside,
  final Future<void> Function(String branch)? onSwitchBranch,
  final ValueChanged<String>? onOpenFile,
  final ValueChanged<String>? onRevealInExplorer,
  final VoidCallback? onClearSourceControlRoot,
  final Future<void> Function()? onRefreshRepository,
  final DateTime Function() now = DateTime.now,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<WorkspaceGitDiffPanel> createState() =>
      _WorkspaceGitDiffPanelState();
}

class _WorkspaceGitDiffPanelState extends ConsumerState<WorkspaceGitDiffPanel> {
  final TextEditingController _messageController = TextEditingController();
  final FocusNode _messageFocusNode = FocusNode();
  final TextEditingController _filterController = TextEditingController();
  final FocusNode _filterFocusNode = FocusNode(debugLabel: 'git-diff-filter');
  final FocusNode _changesListFocusNode = FocusNode(
    debugLabel: 'git-changes-list',
  );
  final Set<String> _collapsedSections = <String>{};
  final Set<String> _collapsedTreeNodes = <String>{};
  final Set<String> _expandedSubmodules = <String>{};
  final GitChangeSelection _changeSelection = GitChangeSelection();
  final GitSourceFileGuard _gitFileGuard = const GitSourceFileGuard();
  final WindowsFileDrag _gitNativeDrag = const WindowsFileDrag();
  final Map<String, GlobalKey> _gitFileDropRowKeys = <String, GlobalKey>{};
  late final WorkspaceFileService _gitFileService;
  late final EditorSessionRegistry _gitEditorSessions;
  _GitSourceClipboard? _gitFileClipboard;
  bool _gitFileTransferBusy = false;
  bool _gitExternalImportActive = false;
  bool _gitNativeDragBusy = false;
  bool _gitNativeDragHandedOff = false;
  late final AiAssistService _aiAssistService;
  bool _generatingCommitMessage = false;
  bool _historyCollapsed = true;
  late final WorkspaceGitHistoryLoader _historyLoader;
  late final WorkspaceGitCommitCompareCache _commitCompareCache;
  int _commitMessageGenerationId = 0;
  bool _seededMergeMessage = false;
  late final _GitDiffPreviewOpening _previewOpening = _GitDiffPreviewOpening(
    () => widget.now(),
  );
  // Status objects are immutable and replaced by the controller on every
  // load, so identity-keyed caches let collapse toggles and unrelated
  // rebuilds skip the sort + tree rebuild.
  GitStatusResult? _cachedStatusSource;
  String _cachedFilterQuery = '';
  GitStatusResult _cachedFilteredStatus = const GitStatusResult(
    entries: <GitChangeEntry>[],
  );
  GitStatusResult? _cachedGroupsSource;
  GitDiffGroupMode? _cachedGroupsMode;
  List<GitChangeGroup> _cachedGroups = const <GitChangeGroup>[];
  int _unifiedGroupsGeneration = 0;
  GitStatusResult? _pendingUnifiedSource;
  List<GitChangeGroup>? _cachedCollapsibleGroups;
  Set<String> _cachedCollapsibleKeys = const <String>{};
  ExternalEditorKind? _pickedExternalEditorKind;
  PageStorageBucket? _pageStorageBucket;
  bool _restoredInitialPanelUiState = false;

  void _applyUnifiedGroups(
    GitStatusResult status,
    List<GitChangeGroup> groups,
  ) {
    setState(() {
      _pendingUnifiedSource = null;
      _cachedGroupsSource = status;
      _cachedGroupsMode = GitDiffGroupMode.unified;
      _cachedGroups = groups;
    });
  }

  @override
  void initState() {
    super.initState();
    _aiAssistService = ref.read(aiAssistServiceProvider);
    _gitFileService = ref.read(workspaceFileServiceProvider);
    _gitEditorSessions = ref.read(editorSessionRegistryProvider);
    final backend = ref.read(gitBackendProvider);
    _historyLoader = WorkspaceGitHistoryLoader(
      backend: backend,
      scopePath: widget.sourceControlScope.path,
      onChanged: _onGitHistoryChanged,
    );
    _commitCompareCache = WorkspaceGitCommitCompareCache(
      backend: backend,
      scopePath: widget.sourceControlScope.path,
    );
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) {
        _maybeSeedMergeMessage(
          ref
              .read(
                workspaceSourceControlControllerProvider(
                  widget.sourceControlScope.path,
                ),
              )
              .asData
              ?.value,
        );
      }
    });
  }

  void _maybeSeedMergeMessage(WorkspaceSourceControlState? data) {
    if (data == null || data.isBusy) {
      return;
    }
    if (!data.repositoryState.mergeInProgress) {
      _seededMergeMessage = false;
      return;
    }
    if (_seededMergeMessage || _messageController.text.trim().isNotEmpty) {
      return;
    }
    final seed = data.repositoryState.mergeMessage?.trim();
    if (seed != null && seed.isNotEmpty) {
      _seededMergeMessage = true;
      _messageController.text = seed;
      _messageController.selection = TextSelection.collapsed(
        offset: seed.length,
      );
      setState(() {});
    }
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _pageStorageBucket = PageStorage.maybeOf(context);
    if (_restoredInitialPanelUiState) {
      return;
    }
    _restorePanelUiState(widget.sourceControlScope.path);
    _restoredInitialPanelUiState = true;
  }

  @override
  void didUpdateWidget(covariant WorkspaceGitDiffPanel oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.sourceControlScope.path != widget.sourceControlScope.path) {
      _savePanelUiState(oldWidget.sourceControlScope.path);
      _aiAssistService.cancel(
        oldWidget.sourceControlScope.path,
        .commitMessage,
      );
      _commitMessageGenerationId += 1;
      _messageController.clear();
      _filterController.clear();
      _collapsedSections.clear();
      _collapsedTreeNodes.clear();
      _expandedSubmodules.clear();
      _changeSelection.clear();
      _gitFileClipboard = null;
      _gitFileDropRowKeys.clear();
      _generatingCommitMessage = false;
      _seededMergeMessage = false;
      _historyCollapsed = true;
      _restorePanelUiState(widget.sourceControlScope.path);
      _historyLoader.rebind(widget.sourceControlScope.path);
      _commitCompareCache.rebind(widget.sourceControlScope.path);
      if (!_historyCollapsed) {
        unawaited(_loadGitHistory());
      }
    }
  }

  @override
  void dispose() {
    _savePanelUiState(widget.sourceControlScope.path);
    _aiAssistService.cancel(widget.sourceControlScope.path, .commitMessage);
    _commitMessageGenerationId += 1;
    _historyLoader.detach();
    _messageController.dispose();
    _messageFocusNode.dispose();
    _filterController.dispose();
    _filterFocusNode.dispose();
    _changesListFocusNode.dispose();
    super.dispose();
  }

  void _setPanelState(VoidCallback fn) => setState(fn);

  Future<void> _openMergeResolver() async {
    final repoState = ref
        .read(
          workspaceSourceControlControllerProvider(
            widget.sourceControlScope.path,
          ),
        )
        .asData
        ?.value
        .repositoryState;
    await showWorkspaceGitMergeResolutionDialog(
      context,
      path: widget.sourceControlScope.path,
      targetBranch: repoState?.branch,
    );
    if (mounted) await _refresh();
  }

  Future<void> _abortMergeFromPanel() async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (_) => const AleraConfirmDialog(
        title: 'Abort Merge?',
        message: 'Aborting restores the repository to its pre-merge state.',
        confirmLabel: 'Abort Merge',
        destructive: true,
      ),
    );
    if (confirmed != true || !mounted) {
      return;
    }
    try {
      await ref
          .read(gitBackendProvider)
          .abortMergeInProgress(widget.sourceControlScope.path);
      if (mounted) {
        AleraToast.show(context, message: 'Merge aborted', tone: .info);
        await _notifier.refresh();
        _invalidateGitHistoryAfterMutation();
      }
    } catch (error) {
      if (mounted) {
        AleraToast.show(context, message: _messageFor(error), tone: .error);
      }
    }
  }

  Future<void> _completeMergeFromPanel() async {
    final state = ref
        .read(
          workspaceSourceControlControllerProvider(
            widget.sourceControlScope.path,
          ),
        )
        .asData
        ?.value;
    final entered = _messageController.text.trim();
    final fallback = state?.repositoryState.mergeMessage?.trim() ?? '';
    final message = entered.isNotEmpty ? entered : fallback;
    if (message.isEmpty) {
      _messageFocusNode.requestFocus();
      AleraToast.show(
        context,
        message: 'Commit message is required to complete the merge.',
        tone: .error,
      );
      return;
    }
    final completed = await _run(
      () => _notifier.commit(message),
      successMessage: 'Merge completed',
    );
    if (completed && mounted) {
      _messageController.clear();
      _setPanelState(() {});
    }
  }

  void _focusFilter() {
    aleraFocusSearchInput(
      focusNode: _filterFocusNode,
      controller: _filterController,
      canFocus: () => mounted && _filterFocusNode.canRequestFocus,
    );
  }

  Widget _focusableChangesList(Widget child) => CallbackShortcuts(
    bindings: <ShortcutActivator, VoidCallback>{
      const SingleActivator(LogicalKeyboardKey.keyC, control: true): () =>
          unawaited(_gitCopyOrCut(cut: false)),
      const SingleActivator(LogicalKeyboardKey.keyC, meta: true): () =>
          unawaited(_gitCopyOrCut(cut: false)),
      const SingleActivator(LogicalKeyboardKey.keyX, control: true): () =>
          unawaited(_gitCopyOrCut(cut: true)),
      const SingleActivator(LogicalKeyboardKey.keyX, meta: true): () =>
          unawaited(_gitCopyOrCut(cut: true)),
      const SingleActivator(LogicalKeyboardKey.keyV, control: true): () =>
          unawaited(_gitPaste()),
      const SingleActivator(LogicalKeyboardKey.keyV, meta: true): () =>
          unawaited(_gitPaste()),
    },
    child: Focus(
      focusNode: _changesListFocusNode,
      child: Listener(
        behavior: HitTestBehavior.deferToChild,
        onPointerDown: (_) => _changesListFocusNode.requestFocus(),
        child: DropTarget(
          onDragDone: (details) {
            if (!fileDropReaches(context, details.globalPosition)) return;
            unawaited(
              _gitImportExternal(
                details.files.map((file) => file.path).toList(growable: false),
                _gitDropDirectoryAt(details.globalPosition),
              ),
            );
          },
          child: DragTarget<TerminalPathDragPayload>(
            onAcceptWithDetails: (details) => unawaited(
              _gitMoveInternalDrag(
                details.data.paths.toList(),
                _gitDropDirectoryAt(details.offset),
              ),
            ),
            builder: (context, candidates, rejected) => child,
          ),
        ),
      ),
    ),
  );

  Object _panelUiStateIdentifier(String scopePath) =>
      'workspace-git-diff-ui:$scopePath';

  void _savePanelUiState(String scopePath) {
    final bucket = _pageStorageBucket;
    if (bucket == null) {
      return;
    }
    bucket.writeState(
      context,
      _GitDiffPanelUiState(
        collapsedSections: Set<String>.from(_collapsedSections),
        collapsedTreeNodes: Set<String>.from(_collapsedTreeNodes),
        expandedSubmodules: Set<String>.from(_expandedSubmodules),
        historyCollapsed: _historyCollapsed,
      ),
      identifier: _panelUiStateIdentifier(scopePath),
    );
  }

  void _restorePanelUiState(String scopePath) {
    final snapshot = _pageStorageBucket?.readState(
      context,
      identifier: _panelUiStateIdentifier(scopePath),
    ) as _GitDiffPanelUiState?;
    if (snapshot == null) {
      return;
    }
    _collapsedSections
      ..clear()
      ..addAll(snapshot.collapsedSections);
    _collapsedTreeNodes
      ..clear()
      ..addAll(snapshot.collapsedTreeNodes);
    _expandedSubmodules
      ..clear()
      ..addAll(snapshot.expandedSubmodules);
    _historyCollapsed = snapshot.historyCollapsed;
  }

  @override
  Widget build(BuildContext context) {
    final sourceControlProvider = workspaceSourceControlControllerProvider(
      widget.sourceControlScope.path,
    );
    ref.listen<AsyncValue<WorkspaceSourceControlState>>(sourceControlProvider, (
      previous,
      next,
    ) {
      final previousData = previous?.asData?.value;
      final nextData = next.asData?.value;
      _maybeSeedMergeMessage(nextData);
      if (previousData == null || nextData == null || nextData.isBusy) {
        return;
      }
      _invalidateGitHistoryAfterRepositoryChange();
    });
    final state = ref.watch(sourceControlProvider);
    final aiAssistSettings = ref.watch(
      settingsControllerProvider.select((settings) => settings.aiAssist),
    );
    final resolvedEditor = ref.watch(resolvedExternalEditorProvider).value;
    final installedEditors =
        ref.watch(installedExternalEditorsProvider).value ??
        const <ExternalEditorSpec>[];
    final panel = Column(
      crossAxisAlignment: .stretch,
      children: <Widget>[
        _SourceControlToolbar(
          messageController: _messageController,
          messageFocusNode: _messageFocusNode,
          filterController: _filterController,
          filterFocusNode: _filterFocusNode,
          viewMode: widget.viewMode,
          groupMode: widget.groupMode,
          state: state,
          aiAssistSettings: aiAssistSettings,
          generatingCommitMessage: _generatingCommitMessage,
          selectedEntries: _selectedChangeEntries(state.asData?.value),
          onStageSelected: () => unawaited(
            _stageSelectedEntries(_selectedChangeEntries(state.asData?.value)),
          ),
          onUnstageSelected: () => unawaited(
            _unstageSelectedEntries(
              _selectedChangeEntries(state.asData?.value),
            ),
          ),
          onDiscardSelected: () => unawaited(
            _discardSelectedEntries(
              _selectedChangeEntries(state.asData?.value),
            ),
          ),
          onClearSelection: () => _setPanelState(_changeSelection.clear),
          allCollapsed: _allVisibleNodesCollapsed(state.asData?.value),
          sourceControlRootLabel: widget.sourceControlScope.relativeRoot,
          onMessageChanged: () => setState(() {}),
          onGenerateCommitMessage: () => unawaited(_generateCommitMessage()),
          onCancelGenerateCommitMessage: _cancelGenerateCommitMessage,
          onFilterChanged: () => _setPanelState(_changeSelection.clear),
          onRefresh: () => unawaited(_refresh()),
          onResolveConflicts: () => unawaited(_openMergeResolver()),
          onCompleteMerge: () => unawaited(_completeMergeFromPanel()),
          onAbortMerge: () => unawaited(_abortMergeFromPanel()),
          onClearSourceControlRoot: widget.onClearSourceControlRoot,
          onToggleCollapseAll: () =>
              _toggleAllVisibleNodes(state.asData?.value),
          onViewModeChanged: widget.onViewModeChanged,
          onGroupModeChanged: widget.onGroupModeChanged,
          canOpenChangesExternally: _openableChangedSourcePaths(
            state.asData?.value,
          ).isNotEmpty,
          externalEditor: resolvedEditor,
          installedExternalEditors: installedEditors,
          onExternalEditorPicked: (kind) => _pickedExternalEditorKind = kind,
          onOpenAll: () => unawaited(_openGitDiff(scope: .all)),
          onPrimaryAction: (action) => unawaited(_runToolbarAction(action)),
          onSelectMenuAction: (action) => unawaited(_handleMenuAction(action)),
        ),
        const Divider(height: 1, color: AleraTokens.borderSubtle),
        Expanded(
          child: LayoutBuilder(
            builder: (context, constraints) => Column(
              children: <Widget>[
                Expanded(
                  child: state.when(
                    loading: () =>
                        const Center(child: CircularProgressIndicator()),
                    error: (error, _) =>
                        _GitDiffMessage(message: _messageFor(error)),
                    data: (data) {
                      final status = _filteredStatus(data.status);
                      final entries = status.entries;
                      if (entries.isEmpty) {
                        return _GitDiffMessage(
                          message: _filterController.text.trim().isEmpty
                              ? 'No changes'
                              : 'No files match the current filter',
                        );
                      }
                      return _focusableChangesList(
                        _GitDiffGroups(
                          groups: _groupsFor(status),
                          filterQuery: _filterController.text,
                          workspacePath: widget.sourceControlScope.path,
                          viewMode: widget.viewMode,
                          busy: data.isBusy,
                          collapsedSections: _collapsedSections,
                          collapsedTreeNodes: _collapsedTreeNodes,
                          expandedSubmodules: _expandedSubmodules,
                          selectedChangeIds: _changeSelection.ids,
                          onSelectDirectory: _selectGitDirectory,
                          onCopyOrCut: (id, cut) =>
                              _gitCopyOrCut(clickedId: id, cut: cut),
                          onPasteInto: (id) => _gitPaste(targetId: id),
                          onNativeDragStarted: () =>
                              _gitNativeDragHandedOff = false,
                          onNativeDragUpdate: _gitMaybeStartNativeDrag,
                          dropKeyForId: _gitDropRowKey,
                          onSelectEntry: _selectChangeEntry,
                          onToggleSection: _toggleSectionCollapsed,
                          onToggleTreeNode: _toggleTreeNodeCollapsed,
                          onToggleSubmodule: _toggleSubmodule,
                          onOpenGitDiff: _openGitDiff,
                          canOpenBeside: widget.onOpenGitDiffBeside != null,
                          onOpenFile: widget.onOpenFile == null
                              ? null
                              : _openWorkspaceFile,
                          onOpenWithDefaultApplication:
                              _openWorkspaceFileWithDefaultApplication,
                          onOpenExternally: _openWorkspaceFileExternally,
                          externalEditor: resolvedEditor,
                          installedExternalEditors: installedEditors,
                          onRevealInExplorer: _revealInExplorer,
                          onViewFileHistory: _openSourceFileHistory,
                          onCompareLatestGitRevision:
                              _compareSourceFileWithLatestGitRevision,
                          onCompareGitBranch: _compareSourceFileWithBranch,
                          onAddToGitIgnore: _addToGitIgnore,
                          onStage: _stageSelectedOrEntry,
                          onUnstage: _unstageSelectedOrEntry,
                          onDiscard: _discardSelectedOrEntry,
                          onStageArea: _stageArea,
                          onUnstageArea: _unstageArea,
                          onDiscardArea: _discardAreaWithConfirmation,
                          onStagePath: _stage,
                          onUnstagePath: _unstage,
                          onDiscardPath: _discard,
                        ),
                      );
                    },
                  ),
                ),
                _GitHistoryPanel(
                  maxBodyHeight:
                      (constraints.maxHeight -
                              AleraTokens.sidebarHeaderHeight -
                              AleraTokens.space6 -
                              AleraTokens.space32)
                          .clamp(0.0, double.infinity),
                  state: _historyPanelState,
                  collapsed: _historyCollapsed,
                  onToggle: _toggleGitHistory,
                  onRefresh: _refreshGitHistory,
                  onLoadCommitFiles: _loadCommitFiles,
                  onOpenCommit: _openCommitDiff,
                  onOpenCommitFile: _openCommitFile,
                  onCopyCommitText: _copyCommitText,
                  onCheckoutCommit: _checkoutCommit,
                  onRevertCommit: _revertCommit,
                  onResetToCommit: _resetToCommit,
                  onRefAction: _handleGitHistoryRefAction,
                  hasExistingWorktree: (branch) =>
                      widget.sourceControlScope.isWorkspaceRoot &&
                      existingWorktreeForBranch(
                            state: ref.read(workbenchControllerProvider),
                            currentWorkspace: widget.workspace,
                            branch: branch,
                          ) !=
                          null,
                  onBoundaryAction: _handleGitHistoryBoundaryAction,
                  currentUpstream: state.asData?.value.repositoryState.upstream,
                  onCommitChanges: _focusCommitMessage,
                  onOpenCommitGraph: () => unawaited(_openCommitGraph()),
                ),
              ],
            ),
          ),
        ),
      ],
    );
    return CallbackShortcuts(
      bindings: <ShortcutActivator, VoidCallback>{
        SingleActivator(
          LogicalKeyboardKey.keyF,
          control: Theme.of(context).platform != TargetPlatform.macOS,
          meta: Theme.of(context).platform == TargetPlatform.macOS,
        ): _focusFilter,
      },
      child: panel,
    );
  }
}
