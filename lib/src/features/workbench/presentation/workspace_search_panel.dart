import 'dart:async';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/design_system/forms/alera_search_focus.dart';
import 'package:alera/src/design_system/forms/alera_text_field.dart';
import 'package:alera/src/design_system/icons/alera_file_icon.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/features/keyboard/domain/key_chord.dart';
import 'package:alera/src/features/workbench/application/workbench_providers.dart';
import 'package:alera/src/features/workbench/application/workspace_search_controller.dart';
import 'package:alera/src/features/workbench/application/workspace_search_file_watcher.dart';
import 'package:alera/src/features/workbench/application/workspace_search_focus_request.dart';
import 'package:alera/src/features/workbench/application/workspace_search_projection.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/rust/api/workspace_search.dart' as native;
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:path/path.dart' as p;

part 'workspace_search_panel_feedback.dart';
part 'workspace_search_panel_inputs.dart';
part 'workspace_search_panel_toolbar.dart';
part 'workspace_search_panel_widgets.dart';

final p.Context _searchPathContext = p.Context(style: p.Style.posix);

class const WorkspaceSearchMatchTarget({
  required final String relativePath,
  required final int line,
  required final int column,
  required final int matchLength,
  final bool beside = false,
});

class const WorkspaceSearchPanel({
  super.key,
  required final Workspace workspace,
  required final ValueChanged<WorkspaceSearchMatchTarget> onOpenMatch,
  final bool visible = true,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<WorkspaceSearchPanel> createState() =>
      _WorkspaceSearchPanelState();
}

class _WorkspaceSearchPanelState extends ConsumerState<WorkspaceSearchPanel> {
  late final TextEditingController _queryController;
  late final FocusNode _queryFocusNode;
  late final TextEditingController _replacementController;
  late final TextEditingController _includeController;
  late final TextEditingController _excludeController;
  WorkspaceSearchFileWatcher? _liveWatcher;
  late WorkspaceSearchController _liveController;
  ProviderSubscription<bool>? _liveQuerySubscription;
  String? _liveWatchPath;
  bool _replaceVisible = false;
  bool _detailsVisible = false;
  String? _initializedOptionalSectionsWorkspaceId;
  native.WorkspaceSearchResult? _cachedProjectionResult;
  WorkspaceSearchProjection? _cachedProjection;
  WorkspaceSearchProjection? _cachedRowsProjection;
  Set<String>? _cachedRowsCollapsedNodeKeys;
  bool? _cachedRowsViewAsTree;
  List<WorkspaceSearchProjectionRow> _cachedRows =
      const <WorkspaceSearchProjectionRow>[];

  @override
  void initState() {
    super.initState();
    _queryController = TextEditingController();
    _queryFocusNode = FocusNode(debugLabel: 'workspace-search-query');
    _replacementController = TextEditingController();
    _includeController = TextEditingController();
    _excludeController = TextEditingController();
    _bindLiveSearch();
    _focusQuery();
  }

  WorkspaceSearchFileWatcher _createLiveWatcher() => WorkspaceSearchFileWatcher(
    files: ref.read(workspaceFileServiceProvider),
    onChanged: (path) {
      if (mounted && _liveWatchPath == path) {
        _liveController.notifyFilesChanged(path);
      }
    },
    onAttached: (path) {
      if (mounted && _liveWatchPath == path) {
        _liveController.activateLiveWorkspace(path);
      }
    },
  );

  @override
  void didUpdateWidget(covariant WorkspaceSearchPanel oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.workspace.id != widget.workspace.id ||
        oldWidget.workspace.path != widget.workspace.path ||
        oldWidget.workspace.hostId != widget.workspace.hostId ||
        oldWidget.workspace.projectId != widget.workspace.projectId ||
        oldWidget.workspace.instanceId != widget.workspace.instanceId) {
      _stopLiveSearch();
      _bindLiveSearch();
    } else if (oldWidget.visible != widget.visible) {
      _syncLiveWatch(
        ref
            .read(workspaceSearchControllerProvider(widget.workspace.id))
            .hasQuery,
      );
    }
    if (!oldWidget.visible && widget.visible) _focusQuery();
  }

  void _bindLiveSearch() {
    final provider = workspaceSearchControllerProvider(widget.workspace.id);
    _liveController = ref.read(provider.notifier);
    _liveQuerySubscription = ref.listenManual<bool>(
      provider.select((state) => state.hasQuery),
      (_, hasQuery) => _syncLiveWatch(hasQuery),
      fireImmediately: true,
    );
  }

  void _syncLiveWatch(bool hasQuery) {
    final path = widget.visible && hasQuery ? widget.workspace.path : null;
    if (path == _liveWatchPath) return;
    if (_liveWatchPath case final previous?) {
      _liveController.suspendLiveRefresh(previous);
    }
    _liveWatchPath = path;
    if (path == null) {
      _liveWatcher?.watch(null);
      return;
    }
    (_liveWatcher ??= _createLiveWatcher()).watch(path);
    final controller = _liveController;
    // Provider mutations must not run synchronously from init/build.
    scheduleMicrotask(() {
      if (mounted &&
          _liveWatchPath == path &&
          identical(controller, _liveController)) {
        controller.activateLiveWorkspace(path, reconcileInFlight: false);
      }
    });
  }

  void _stopLiveSearch() {
    _liveQuerySubscription?.close();
    _liveQuerySubscription = null;
    if (_liveWatchPath case final path?) {
      _liveController.suspendLiveRefresh(path);
    }
    _liveWatchPath = null;
    _liveWatcher?.watch(null);
  }

  void _focusQuery() {
    aleraFocusSearchInput(
      focusNode: _queryFocusNode,
      controller: _queryController,
      canFocus: () =>
          mounted && widget.visible && _queryFocusNode.canRequestFocus,
    );
  }

  @override
  void dispose() {
    _stopLiveSearch();
    _liveWatcher?.dispose();
    _queryController.dispose();
    _queryFocusNode.dispose();
    _replacementController.dispose();
    _includeController.dispose();
    _excludeController.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    ref.listen<int>(
      workspaceSearchFocusRequestProvider,
      (_, _) => _focusQuery(),
    );
    final provider = workspaceSearchControllerProvider(widget.workspace.id);
    final state = ref.watch(provider);
    _syncController(_queryController, state.query);
    _syncController(_replacementController, state.replacement);
    _syncController(_includeController, state.includePattern);
    _syncController(_excludeController, state.excludePattern);
    _initializeOptionalSections(state);
    final controller = ref.read(provider.notifier);
    final projection = _projectionFor(state.result);
    final collapsibleNodeKeys =
        projection?.collapsibleNodeKeys(viewAsTree: state.viewAsTree) ??
        const <String>{};
    final allResultsCollapsed =
        collapsibleNodeKeys.isNotEmpty &&
        collapsibleNodeKeys.every(state.collapsedResultNodeKeys.contains);
    final rows = _rowsFor(projection, state);
    return Column(
      crossAxisAlignment: .stretch,
      children: <Widget>[
        _SearchToolbar(
          state: state,
          allResultsCollapsed: allResultsCollapsed,
          onRefresh: () => unawaited(
            controller.searchNow(widget.workspace.path, retainResults: true),
          ),
          onClear: controller.clearSearchResults,
          onToggleIncludeIgnored: () =>
              controller.toggleIncludeIgnored(widget.workspace.path),
          onToggleViewAsTree: controller.toggleViewAsTree,
          onToggleAllResultsCollapsed: controller.toggleAllResultsCollapsed,
        ),
        Padding(
          padding: const EdgeInsets.fromLTRB(
            AleraTokens.space4,
            AleraTokens.space8,
            AleraTokens.space8,
            AleraTokens.space8,
          ),
          child: Column(
            crossAxisAlignment: .stretch,
            children: <Widget>[
              _WorkspaceSearchInputs(
                queryController: _queryController,
                queryFocusNode: _queryFocusNode,
                queryAutofocus: widget.visible,
                replacementController: _replacementController,
                includeController: _includeController,
                excludeController: _excludeController,
                state: state,
                replaceVisible: _replaceVisible,
                detailsVisible: _detailsVisible,
                canReplaceAll: _canReplaceAll(state),
                onToggleReplace: _toggleReplacement,
                onToggleDetails: _toggleDetails,
                onQueryChanged: (value) =>
                    controller.setQuery(widget.workspace.path, value),
                onQuerySubmitted: (_) =>
                    unawaited(controller.searchNow(widget.workspace.path)),
                onReplacementChanged: (value) =>
                    controller.setReplacement(widget.workspace.path, value),
                onIncludeChanged: (value) =>
                    controller.setIncludePattern(widget.workspace.path, value),
                onExcludeChanged: (value) =>
                    controller.setExcludePattern(widget.workspace.path, value),
                onToggleCaseSensitive: () =>
                    controller.toggleCaseSensitive(widget.workspace.path),
                onToggleWholeWord: () =>
                    controller.toggleWholeWord(widget.workspace.path),
                onToggleUseRegex: () =>
                    controller.toggleUseRegex(widget.workspace.path),
                onTogglePreserveCase: () =>
                    controller.togglePreserveCase(widget.workspace.path),
                onReplaceAll: () => unawaited(_replace(const <String>[])),
              ),
            ],
          ),
        ),
        _SearchSummary(state: state),
        if (state.error case final error?)
          Padding(
            padding: const EdgeInsets.fromLTRB(
              AleraTokens.space8,
              0,
              AleraTokens.space8,
              AleraTokens.space8,
            ),
            child: Text(
              error,
              style: Theme.of(context).textTheme.bodySmall
                  ?.copyWith(color: AleraTokens.error),
            ),
          ),
        const Divider(height: 1, color: AleraTokens.borderSubtle),
        Expanded(
          child: rows.isEmpty
              ? _SearchEmptyState(state: state)
              : ListView.builder(
                  itemCount: rows.length,
                  itemBuilder: (context, index) {
                    final item = rows[index];
                    return switch (item) {
                      WorkspaceSearchProjectionDirectoryRow(
                        :final name,
                        :final path,
                        :final depth,
                        :final matchCount,
                      ) =>
                        _SearchDirectoryResultRow(
                          name: name,
                          matchCount: matchCount,
                          depth: depth,
                          collapsed: state.collapsedResultNodeKeys.contains(
                            workspaceSearchDirectoryNodeKey(path),
                          ),
                          onToggleCollapsed: () =>
                              controller.toggleResultNodeCollapsed(
                                workspaceSearchDirectoryNodeKey(path),
                              ),
                        ),
                      WorkspaceSearchProjectionFileRow(
                        :final file,
                        :final depth,
                      ) =>
                        _SearchFileResultRow(
                          file: file,
                          collapsed: state.collapsedResultNodeKeys.contains(
                            workspaceSearchFileNodeKey(file.relativePath),
                          ),
                          depth: depth,
                          showDirectory: !state.viewAsTree,
                          replacing: state.replacing,
                          onToggleCollapsed: () =>
                              controller.toggleResultNodeCollapsed(
                                workspaceSearchFileNodeKey(file.relativePath),
                              ),
                          onReplaceFile:
                              _replaceVisible &&
                                  workspaceSearchCanReplaceFile(state)
                              ? () => unawaited(
                                  _replace(
                                    file.matches.map((match) => match.id),
                                  ),
                                )
                              : null,
                        ),
                      WorkspaceSearchProjectionMatchRow(
                        :final file,
                        :final match,
                        :final depth,
                      ) =>
                        _SearchMatchResultRow(
                          file: file,
                          match: match,
                          depth: depth,
                          replacing: state.replacing,
                          showReplacementPreview: _replaceVisible,
                          onOpen: () => widget.onOpenMatch(
                            WorkspaceSearchMatchTarget(
                              relativePath: file.relativePath,
                              line: match.line,
                              column: match.column,
                              matchLength: match.matchLength,
                              beside: isOpenBesideModifierPressed(
                                Theme.of(context).platform,
                              ),
                            ),
                          ),
                          onReplace: _replaceVisible && _canReplace(state)
                              ? () => unawaited(_replace(<String>[match.id]))
                              : null,
                        ),
                    };
                  },
                ),
        ),
      ],
    );
  }

  bool _canReplace(WorkspaceSearchState state) {
    return state.hasQuery &&
        !state.loading &&
        !state.resultStale &&
        !state.replacing &&
        (state.result?.totalMatches ?? 0) > 0;
  }

  bool _canReplaceAll(WorkspaceSearchState state) {
    return _canReplace(state) && state.result?.truncated != true;
  }

  Future<void> _replace(Iterable<String> matchIds) async {
    final provider = workspaceSearchControllerProvider(widget.workspace.id);
    try {
      final result = await ref
          .read(provider.notifier)
          .replaceMatches(
            workspacePath: widget.workspace.path,
            matchIds: matchIds,
            editorSessions: ref.read(editorSessionRegistryProvider),
          );
      if (!mounted) {
        return;
      }
      final conflictMessage = workspaceSearchReplaceConflictMessage(result);
      if (conflictMessage != null) {
        AleraToast.show(context, message: conflictMessage, tone: .error);
        return;
      }
      AleraToast.show(
        context,
        message:
            'Replaced ${result.matchesReplaced} ${result.matchesReplaced == 1 ? 'match' : 'matches'}.',
      );
    } catch (_) {
      final message = ref.read(provider).error;
      if (!mounted || message == null) {
        return;
      }
      AleraToast.show(context, message: message, tone: .error);
    }
  }

  void _syncController(TextEditingController controller, String value) {
    if (controller.text == value) {
      return;
    }
    controller.value = TextEditingValue(
      text: value,
      selection: .collapsed(offset: value.length),
    );
  }

  void _initializeOptionalSections(WorkspaceSearchState state) {
    if (_initializedOptionalSectionsWorkspaceId == widget.workspace.id) {
      return;
    }
    _replaceVisible = state.replacement.isNotEmpty;
    _detailsVisible =
        state.includePattern.isNotEmpty || state.excludePattern.isNotEmpty;
    _initializedOptionalSectionsWorkspaceId = widget.workspace.id;
  }

  void _toggleReplacement() {
    setState(() => _replaceVisible = !_replaceVisible);
  }

  void _toggleDetails() {
    setState(() => _detailsVisible = !_detailsVisible);
  }

  WorkspaceSearchProjection? _projectionFor(
    native.WorkspaceSearchResult? result,
  ) {
    if (result == null) {
      _cachedProjectionResult = null;
      _cachedProjection = null;
      return null;
    }
    if (!identical(_cachedProjectionResult, result)) {
      _cachedProjectionResult = result;
      _cachedProjection = WorkspaceSearchProjection(result);
    }
    return _cachedProjection;
  }

  List<WorkspaceSearchProjectionRow> _rowsFor(
    WorkspaceSearchProjection? projection,
    WorkspaceSearchState state,
  ) {
    if (identical(_cachedRowsProjection, projection) &&
        identical(
          _cachedRowsCollapsedNodeKeys,
          state.collapsedResultNodeKeys,
        ) &&
        _cachedRowsViewAsTree == state.viewAsTree) {
      return _cachedRows;
    }
    _cachedRowsProjection = projection;
    _cachedRowsCollapsedNodeKeys = state.collapsedResultNodeKeys;
    _cachedRowsViewAsTree = state.viewAsTree;
    _cachedRows =
        projection?.rows(
          collapsedResultNodeKeys: state.collapsedResultNodeKeys,
          viewAsTree: state.viewAsTree,
        ) ??
        const <WorkspaceSearchProjectionRow>[];
    return _cachedRows;
  }
}
