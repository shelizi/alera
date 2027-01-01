import 'dart:async';
import 'dart:io';
import 'dart:math' as math;

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera/src/design_system/feedback/alera_empty_state.dart';
import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/design_system/menus/alera_dropdown_entry.dart';
import 'package:alera/src/design_system/typography/alera_search_highlighted_text.dart';
import 'package:alera/src/features/keyboard/domain/key_chord.dart';
import 'package:alera/src/features/shell/presentation/workspace_branch_tree_projection.dart';
import 'package:alera/src/features/workbench/application/workbench_controller.dart';
import 'package:alera/src/features/workbench/application/mcp_preview_snapshot.dart';
import 'package:alera/src/features/workbench/application/mcp_git_history_snapshot.dart';
import 'package:alera/src/features/workbench/application/branch_compare_current_service.dart';
import 'package:alera/src/features/workbench/application/git_history_page_times.dart';
import 'package:alera/src/features/workbench/application/workbench_branch_favorites.dart';
import 'package:alera/src/features/workbench/application/workspace_source_control_controller.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_source_control_scope.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/features/workbench/domain/workbench_view_prefs.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_history_actions.dart';
import 'package:alera/src/features/workbench/presentation/git_history_relative_time.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_branch_compare_dialog.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_history_graph.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_review_scope.dart';
import 'package:alera/src/shared/infra/git/git_commit_ops_models.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:alera/src/shared/infra/git/git_exception.dart';
import 'package:alera/src/shared/infra/git/git_history_graph.dart';
import 'package:alera/src/shared/infra/git/git_providers.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show ScrollDirection;
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

part 'workspace_git_history_commit_refs.dart';
part 'workspace_git_history_commit_row.dart';
part 'workspace_git_history_surface_favorites.dart';
part 'workspace_git_history_surface_refresh.dart';
part 'workspace_git_history_surface_toolbar.dart';
part 'workspace_git_history_surface_actions.dart';
part 'workspace_git_history_surface_perspective.dart';
part 'workspace_git_history_surface_filters.dart';
part 'workspace_git_history_surface_ref_actions.dart';
part 'workspace_git_history_surface_branch_compare.dart';

const String _allBranchesPerspective = '__all_branches__';
const String _favoritesPerspective = '__favorite_branches__';
const String _headPerspective = '__head__';
const String _headRef = 'HEAD';

/// Main-area commit graph tab. Walks every branch tip by default and pages
/// history in with offset pagination, keeping swimlanes continuous across
/// page boundaries by seeding each page with the previous row's lanes.
class const WorkspaceGitHistorySurface({
  super.key,
  required final Workspace workspace,
  required final WorkspaceTabRecord tab,
}) extends ConsumerStatefulWidget {
  static const int pageSize = 200;

  @override
  ConsumerState<WorkspaceGitHistorySurface> createState() =>
      _WorkspaceGitHistorySurfaceState();
}

class _WorkspaceGitHistorySurfaceState
    extends ConsumerState<WorkspaceGitHistorySurface> {
  final ScrollController _verticalController = ScrollController();
  final ScrollController _horizontalController = ScrollController();
  final Map<String, GitCommitCompareResult> _compareCache =
      <String, GitCommitCompareResult>{};
  String? _compareAnchorId;

  List<GitHistoryItem> _items = const <GitHistoryItem>[];
  List<GitHistoryItemViewModel> _viewModels = const <GitHistoryItemViewModel>[];
  Map<String, GitHistoryGraphColorId?> _colorMap =
      const <String, GitHistoryGraphColorId?>{};
  GitHistoryItemRef? _currentRef;
  GitHistoryItemRef? _remoteRef;
  GitHistoryItemRef? _baseRef;
  bool _hasIncomingChanges = false;
  bool _hasOutgoingChanges = false;
  String? _mergeBase;
  late bool _allBranches = widget.tab.gitHistoryAllBranches;
  late bool _favoritesOnly = widget.tab.gitHistoryFavoritesOnly;
  late String? _selectedRef = widget.tab.gitHistorySelectedRef;
  List<String> _branches = const <String>[];
  String? _currentBranch;
  late WorkspaceGitHistoryMergedBranchVisibility _mergedBranchVisibility =
      widget.tab.gitHistoryMergedBranchVisibility;
  late String? _mergedIntoRef = widget.tab.gitHistoryMergedIntoRef;
  Set<String> _mergedBranches = const <String>{};
  String? _mergedIntoRevision;
  int _mergedBranchRefreshGeneration = 0;
  int _perspectiveSelectionGeneration = 0;
  int _branchDiscoveryGeneration = 0;
  Future<void>? _branchDiscovery;
  bool _loading = false;
  bool _loadingMore = false;
  bool _hasMore = false;
  bool _pageFailed = false;
  // Initial all-branches navigation follows HEAD; subsequent manual scrolling
  // and explicit branch filters take priority over automatic positioning.
  bool _headAutofocusPending = true;
  String? _error;
  int _generation = 0;
  late final McpPreviewRegistry _mcpPreviewRegistry;
  late final Workspace _mcpWorkspace;
  late final WorkspaceTabRecord _mcpTab;
  bool _mcpLoaded = false;

  McpPreviewSnapshot? _mcpSnapshot() {
    if (!mounted ||
        !_mcpLoaded ||
        _loading ||
        _error != null ||
        widget.workspace.id != _mcpWorkspace.id ||
        widget.workspace.path != _mcpWorkspace.path ||
        widget.tab.id != _mcpTab.id ||
        widget.tab.workspaceId != _mcpTab.workspaceId ||
        widget.tab.kind != WorkspaceTabKind.gitHistory ||
        widget.tab.gitDiffRoot != _mcpTab.gitDiffRoot ||
        widget.tab.gitHistoryFilePath != _mcpTab.gitHistoryFilePath) {
      return null;
    }
    final text = projectMcpGitHistory(
      _viewModels
          .where(
            (row) =>
                row.kind == GitHistoryItemViewModelKind.node ||
                row.kind == GitHistoryItemViewModelKind.head,
          )
          .map((row) => row.historyItem),
      hasMore: _hasMore,
      pageFailed: _pageFailed,
    );
    return (text: text, dirty: false);
  }

  void _setSurfaceState(VoidCallback fn) => setState(fn);

  @override
  void initState() {
    super.initState();
    _mcpWorkspace = widget.workspace;
    _mcpTab = widget.tab;
    _mcpPreviewRegistry = ref.read(mcpPreviewRegistryProvider);
    _mcpPreviewRegistry.register(_mcpWorkspace, _mcpTab, this, _mcpSnapshot);
    _verticalController.addListener(_onScroll);
    unawaited(_initializeHistory());
  }

  @override
  void dispose() {
    _mcpPreviewRegistry.unregister(_mcpWorkspace, _mcpTab, this);
    _generation += 1;
    _verticalController.dispose();
    _horizontalController.dispose();
    super.dispose();
  }

  WorkspaceSourceControlScope get _sourceControlScope {
    final root = normalizeSourceControlRootRelativePath(widget.tab.gitDiffRoot);
    if (root == null) {
      return WorkspaceSourceControlScope(
        workspaceId: widget.workspace.id,
        workspacePath: widget.workspace.path,
        path: widget.workspace.path,
      );
    }
    return WorkspaceSourceControlScope(
      workspaceId: widget.workspace.id,
      workspacePath: widget.workspace.path,
      path: sourceControlRootAbsolutePath(
        workspacePath: widget.workspace.path,
        relativeRoot: root,
      ),
      relativeRoot: root,
    );
  }

  void _onScroll() {
    if (!_verticalController.hasClients ||
        !_hasMore ||
        _loading ||
        _loadingMore ||
        _pageFailed) {
      return;
    }
    final position = _verticalController.position;
    if (position.pixels >= position.maxScrollExtent - 160) {
      unawaited(_loadMore());
    }
  }

  void _focusHeadIfNeeded(int generation) {
    if (!_headAutofocusPending || generation != _generation || !mounted) {
      return;
    }
    if (!_allBranches ||
        _favoritesOnly ||
        widget.tab.gitHistoryFilePath != null) {
      _headAutofocusPending = false;
      return;
    }
    final revision = _currentRef?.revision;
    if (revision == null || revision.isEmpty) {
      _headAutofocusPending = false;
      return;
    }
    final index = _viewModels.indexWhere(
      (row) => row.historyItem.id == revision,
    );
    if (index >= 0) {
      if (!_verticalController.hasClients) return;
      final position = _verticalController.position;
      const height = GitHistoryGraphPainter.laneHeight;
      final targetOffset =
          index * height - (position.viewportDimension - height) / 2;
      // The next history page can complete during a post-frame callback,
      // before ListView has recomputed its maxScrollExtent for the new rows.
      // Derive the extent from fixed-height commit rows so HEAD is not left
      // exactly one row below the viewport.
      final projectedMaxExtent = math.max(
        position.maxScrollExtent,
        math.max(0.0, _viewModels.length * height - position.viewportDimension),
      );
      _headAutofocusPending = false;
      _verticalController.jumpTo(
        targetOffset.clamp(0.0, projectedMaxExtent).toDouble(),
      );
      return;
    }
    if (!_hasMore || _pageFailed) {
      _headAutofocusPending = false;
    } else if (!_loadingMore) {
      // HEAD may be deeper than the first page in a multi-branch history.
      unawaited(_loadMore());
    }
  }

  // Called inside setState, including before an asynchronous perspective
  // preparation. Old rows must not remain actionable under a new label.
  void _resetHistoryForReload() {
    ++_generation;
    _mcpLoaded = false;
    _items = const <GitHistoryItem>[];
    _viewModels = const <GitHistoryItemViewModel>[];
    _compareAnchorId = null;
    _hasMore = false;
    _pageFailed = false;
    _error = null;
    _loading = true;
    _loadingMore = false;
    _hasIncomingChanges = false;
    _hasOutgoingChanges = false;
    _mergeBase = null;
  }

  Future<void> _reload() async {
    setState(_resetHistoryForReload);
    final generation = _generation;
    final watch = Stopwatch()..start();
    try {
      final result = await ref
          .read(gitBackendProvider)
          .history(
            _sourceControlScope.path,
            limit: WorkspaceGitHistorySurface.pageSize,
            baseRef: _allBranches ? null : _selectedRef,
            includeAllRefs: _allBranches,
            includedRefs: _includedRefs,
            filePath: widget.tab.gitHistoryFilePath,
          );
      if (!mounted || generation != _generation) {
        return;
      }
      final query = watch.elapsed;
      setState(() => _applyFirstPage(result));
      _notePageTimes(0, result.items.length, query, watch.elapsed - query);
      // A short first page may not fill the viewport, which means the scroll
      // listener never fires, so pull the next page eagerly instead.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && generation == _generation) {
          _focusHeadIfNeeded(generation);
          _onScroll();
        }
      });
    } catch (error) {
      if (!mounted || generation != _generation) {
        return;
      }
      setState(() {
        _loading = false;
        _error = error.toString();
      });
    }
  }

  // Called inside setState.
  void _applyFirstPage(GitHistoryResult result) {
    _items = result.items;
    _mcpLoaded = true;
    _hasMore = result.hasMore;
    _loading = false;
    _currentRef = result.currentRef;
    _remoteRef = result.remoteRef;
    _baseRef = _selectedRef == null ? result.baseRef : null;
    _hasIncomingChanges = _selectedRef == null && result.hasIncomingChanges;
    _hasOutgoingChanges = _selectedRef == null && result.hasOutgoingChanges;
    _mergeBase = result.mergeBase;
    _colorMap = buildDefaultGitHistoryColorMap(
      currentRef: result.currentRef,
      remoteRef: result.remoteRef,
      baseRef: _selectedRef == null ? result.baseRef : null,
    );
    final projection = _buildProjection(_filteredHistoryItems(result.items));
    _viewModels = projection.viewModels;
  }

  Future<void> _loadMore() async {
    if (_loadingMore || !_hasMore) {
      return;
    }
    final generation = _generation;
    setState(() {
      _loadingMore = true;
      _pageFailed = false;
    });
    final skipped = _items.length;
    final watch = Stopwatch()..start();
    try {
      final result = await ref
          .read(gitBackendProvider)
          .history(
            _sourceControlScope.path,
            limit: WorkspaceGitHistorySurface.pageSize,
            baseRef: _allBranches ? null : _selectedRef,
            includeAllRefs: _allBranches,
            includedRefs: _includedRefs,
            filePath: widget.tab.gitHistoryFilePath,
            offset: _items.length,
          );
      if (!mounted || generation != _generation) {
        return;
      }
      final query = watch.elapsed;
      setState(() {
        _items = <GitHistoryItem>[..._items, ...result.items];
        final projection = _buildProjection(_filteredHistoryItems(_items));
        _viewModels = projection.viewModels;
        _hasMore = result.hasMore;
        _loadingMore = false;
      });
      _notePageTimes(
        skipped,
        result.items.length,
        query,
        watch.elapsed - query,
      );
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && generation == _generation) {
          _focusHeadIfNeeded(generation);
          _onScroll();
        }
      });
    } catch (_) {
      if (!mounted || generation != _generation) {
        return;
      }
      setState(() {
        _loadingMore = false;
        _pageFailed = true;
      });
    }
  }

  void _notePageTimes(
    int skipped,
    int rows,
    Duration query,
    Duration projection,
  ) {
    final line = gitHistoryPageTimes.note(
      skipped: skipped,
      rows: rows,
      query: query,
      projection: projection,
    );
    if (line != null) Logger('GitHistoryPerf').info(line);
  }

  GitHistoryProjectionPage _buildProjection(
    List<GitHistoryItem> items, {
    GitHistoryProjectionContinuation continuation =
        const GitHistoryProjectionContinuation(),
  }) {
    return buildGitHistoryProjectionPage(
      items,
      colorMap: _colorMap,
      currentRef: _currentRef,
      remoteRef: _remoteRef,
      baseRef: _baseRef,
      addIncomingChanges: _hasIncomingChanges,
      addOutgoingChanges: _hasOutgoingChanges,
      mergeBase: _mergeBase,
      continuation: continuation,
    );
  }

  @override
  Widget build(BuildContext context) {
    final favoritesProvider = workbenchControllerProvider.select(
      (state) =>
          state.viewPrefs.favoriteBranchesByRepository[_favoriteScopeKey] ??
          const <String>{},
    );
    ref.watch(favoritesProvider);
    ref.listen(favoritesProvider, (previous, next) {
      if (_favoritesOnly && !setEquals(previous, next)) unawaited(_reload());
    });
    return DecoratedBox(
      decoration: const BoxDecoration(color: AleraTokens.surface),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          _buildToolbar(context),
          const Divider(height: 1, color: AleraTokens.borderSubtle),
          Expanded(child: _buildBody(context)),
        ],
      ),
    );
  }

  Widget _buildBody(BuildContext context) {
    if (_error != null && _items.isEmpty) {
      return AleraEmptyState(message: _error!);
    }
    if (_viewModels.isEmpty) {
      if (_loading) {
        return const Center(
          child: SizedBox(
            width: 16,
            height: 16,
            child: CircularProgressIndicator(strokeWidth: 2),
          ),
        );
      }
      return AleraEmptyState(
        message: _favoritesOnly
            ? 'No favorite branch commits'
            : 'No commits yet',
      );
    }
    return LayoutBuilder(
      builder: (context, constraints) {
        final graphWidth = _viewModels.fold<double>(
          0,
          (width, viewModel) =>
              math.max(width, GitHistoryGraph.widthFor(viewModel)),
        );
        const double minContentWidth = 320;
        final contentWidth = math.max(
          constraints.maxWidth,
          graphWidth + minContentWidth,
        );
        return Scrollbar(
          controller: _horizontalController,
          child: SingleChildScrollView(
            controller: _horizontalController,
            scrollDirection: .horizontal,
            child: SizedBox(
              width: contentWidth,
              child: Scrollbar(
                controller: _verticalController,
                child: NotificationListener<UserScrollNotification>(
                  onNotification: (notification) {
                    if (notification.direction != ScrollDirection.idle) {
                      _headAutofocusPending = false;
                    }
                    return false;
                  },
                  child: ListView.builder(
                    controller: _verticalController,
                    itemCount:
                        _viewModels.length +
                        ((_loadingMore || _pageFailed) ? 1 : 0),
                    itemBuilder: (context, index) {
                      if (index >= _viewModels.length) {
                        return _buildFooter();
                      }
                      final viewModel = _viewModels[index];
                      final boundary = _isBoundary(viewModel);
                      return _CommitGraphRow(
                        viewModel: viewModel,
                        favoriteBranches: _favoriteBranches,
                        onToggleFavorite: _toggleFavorite,
                        graphWidth: graphWidth,
                        isCompareAnchor:
                            _compareAnchorId == viewModel.historyItem.id,
                        onTap: () =>
                            unawaited(_handleCommitTap(viewModel.historyItem)),
                        onOpenActions: boundary && _reviewing
                            ? null
                            : boundary
                            ? (position) =>
                                  unawaited(_openBoundaryMenu(position))
                            : (position) => unawaited(
                                _openCommitMenu(
                                  viewModel.historyItem,
                                  position,
                                ),
                              ),
                        onOpenRefActions: boundary || _reviewing
                            ? null
                            : (itemRef, position) =>
                                  unawaited(_openRefMenu(itemRef, position)),
                      );
                    },
                  ),
                ),
              ),
            ),
          ),
        );
      },
    );
  }

  bool get _reviewing => WorkspaceGitReviewScope.maybeOf(context) != null;

  static bool _isBoundary(GitHistoryItemViewModel viewModel) {
    return viewModel.kind == GitHistoryItemViewModelKind.incomingChanges ||
        viewModel.kind == GitHistoryItemViewModelKind.outgoingChanges;
  }

  Widget _buildFooter() {
    if (_pageFailed) {
      return SizedBox(
        height: 32,
        child: Center(
          child: TextButton(
            onPressed: () => unawaited(_loadMore()),
            child: Text(
              'Could not load more commits. Retry',
              style: Theme.of(context).textTheme.labelSmall
                  ?.copyWith(color: AleraTokens.accent),
            ),
          ),
        ),
      );
    }
    return const SizedBox(
      height: 32,
      child: Center(
        child: SizedBox(
          width: 14,
          height: 14,
          child: CircularProgressIndicator(strokeWidth: 2),
        ),
      ),
    );
  }
}
