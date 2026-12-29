import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';

import 'dart:async';
import 'dart:math' as math;

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_search_field.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_browser_search.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_graph.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_history_refs.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_history_perf.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_read_cache.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_integration.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_integration_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_refs_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_archive_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_checkout_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_compare_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_graph_gutter.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_history_commit_text.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_history_list.dart';
import 'package:flutter/material.dart';
import 'package:flutter/foundation.dart' show SynchronousFuture;
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

enum _GitHistoryAction {
  details,
  changes,
  selectBase,
  compareWithBase,
  cherryPick,
  revert,
  createTag,
  createBranch,
  createWorktree,
  mergeCommit,
  rebaseCommit,
  reset,
  dropCommit,
  copySubject,
  archive,
  checkout,
}

/// A connection-bound first page or presentation-only saved-branch preview.
/// Its shared cache key was reserved before the Host request started.
typedef MobileGitInitialHistory = ({
  MobileGitReadKey key,
  Object source,
  MobileWorkspaceGitHistory history,
});

/// Read-only, bounded commit history from HEAD or registered repository branches.
/// History never exposes arbitrary Git ref lookups or shell commands.
class WorkspaceGitHistoryScreen extends ConsumerStatefulWidget {
  const WorkspaceGitHistoryScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.workspaceName,
    this.embedded = false,
    this.readOnly = false,
    this.initialScope = MobileGitBranchScope.head,
    this.initialBranch,
    this.initialTag,
    this.initialHistory,
    this.initialRevalidation,
    this.initialTiming,
    this.scopeNotice,
    this.visitScope,
  });

  final String hostId;
  final String workspaceId;
  final String workspaceName;
  final bool embedded;

  /// Offers nothing that changes the repository.
  final bool readOnly;
  final MobileGitBranchScope initialScope;
  final MobileGitSelectedBranch? initialBranch;
  final MobileGitSelectedTag? initialTag;
  final MobileGitInitialHistory? initialHistory;

  /// When supplied, initialHistory is only a preview until this same saved
  /// ref resolver confirms its exact selection and current history.
  final Future<MobileGitInitialHistory?>? initialRevalidation;
  final MobileGitHistoryTiming? initialTiming;
  final String? scopeNotice;
  final String? visitScope;

  @override
  ConsumerState<WorkspaceGitHistoryScreen> createState() =>
      _WorkspaceGitHistoryScreenState();
}

class _WorkspaceGitHistoryScreenState
    extends ConsumerState<WorkspaceGitHistoryScreen> {
  static final Logger _logger = Logger('WorkspaceGitHistoryScreen');
  late Future<MobileWorkspaceGitHistory> _history;
  int _limit = 60;
  late MobileGitBranchScope _scope = widget.initialScope;
  late MobileGitSelectedBranch? _selectedBranch = widget.initialBranch;
  late MobileGitSelectedTag? _selectedTag = widget.initialTag;
  MobileWorkspaceGitHistory? _extendedHistory;
  MobileWorkspaceGitHistory? _displayHistory;
  MobileGitReadKey? _displayKey;
  Object? _displaySource;
  bool _historyReady = false;
  MobileGitHistoryTiming? _loadTiming;
  late final _readCache = ref.read(mobileGitReadCacheProvider);
  MobileGitReadKey get _cacheKey {
    final seed = widget.initialHistory;
    if (seed != null &&
        seed.key.host == widget.hostId &&
        seed.key.workspace == widget.workspaceId &&
        _scope == MobileGitBranchScope.all &&
        _selectedTag == null &&
        _limit == 60 &&
        sameMobileGitBranch(_selectedBranch, seed.history.selectedBranch)) {
      return seed.key;
    }
    return (
      host: widget.hostId,
      workspace: widget.workspaceId,
      view: 'history',
      perspective: (
        _scope,
        _selectedBranch?.name,
        _selectedBranch?.remote,
        _selectedTag?.name,
        _selectedTag?.objectOid,
        _selectedTag?.commitOid,
        _limit,
      ),
    );
  }

  MobileWorkspaceGitHistory? _peekHistory(
    MobileGitReadKey key,
    Object? source,
  ) {
    final history = _readCache.peek<MobileWorkspaceGitHistory>(key, source);
    return history != null &&
            history.branchScope == _scope.wireName &&
            sameMobileGitBranch(_selectedBranch, history.selectedBranch) &&
            sameMobileGitTag(_selectedTag, history.selectedTag)
        ? history
        : null;
  }

  bool get _currentSource =>
      _displaySource != null &&
      identical(
        _displaySource,
        ref.read(hostConnectionControllerProvider(widget.hostId)).asData?.value,
      );
  bool get _freshHistory =>
      _historyReady && _currentSource && _displayKey == _cacheKey;
  int _generation = 0;
  bool _loadingMore = false;
  bool _choosingBranch = false;
  String? _loadMoreError;
  final _search = TextEditingController();
  String? _comparisonBase;
  bool _showGraph = true;
  int _firstLane = 0;
  List<MobileWorkspaceGitCommit>? _graphSource;
  MobileGitGraphLayout? _graph;
  MobileGitGraphBuilder? _graphBuilder;
  final _scroll = ScrollController(keepScrollOffset: false);
  bool _prefetchScheduled = false;
  bool _scrollingDown = false;
  double _laneSpacing = MobileGitGraphGutter.laneWidth;
  bool _fitGraph = false;
  double _laneDrag = 0;
  final _historyRefs = MobileGitHistoryRefs();
  List<MobileWorkspaceGitCommit>? _filteredSource;
  String? _filterText;
  List<MobileWorkspaceGitCommit> _filtered = const [];
  final _searchIndex = MobileGitCommitSearch();
  MobileGitHistoryAnchor _anchor = mobileGitHistoryTop;
  MobileGitReadKey? _viewportOwner;
  Object? _viewportSource;

  MobileGitReadKey get _viewportKey => (
    host: widget.hostId,
    workspace: widget.workspaceId,
    view: 'historyViewport',
    perspective: (
      widget.embedded,
      widget.visitScope,
      _scope,
      _selectedBranch?.name,
      _selectedBranch?.remote,
      _selectedTag?.name,
      _selectedTag?.objectOid,
      _selectedTag?.commitOid,
    ),
  );

  void _adoptViewport(Object? source) {
    final key = _viewportKey;
    if (_viewportOwner == key && identical(_viewportSource, source)) return;
    _viewportOwner = key;
    _viewportSource = source;
    _resetGraph();
    final saved = _readCache.peek<MobileGitHistoryViewport>(key, source);
    final query = saved?.query ?? '';
    _search.value = TextEditingValue(
      text: query,
      selection: TextSelection.collapsed(offset: query.length),
    );
    _showGraph = saved?.showGraph ?? true;
    _fitGraph = saved?.fitGraph ?? false;
    _firstLane = saved?.firstLane ?? 0;
    _laneSpacing = saved?.laneSpacing ?? MobileGitGraphGutter.laneWidth;
    _anchor = saved?.anchor ?? mobileGitHistoryTop;
  }

  void _rememberViewport() {
    final source = _viewportSource;
    if (!mounted ||
        source == null ||
        _viewportOwner != _viewportKey ||
        !identical(source, _displaySource) ||
        !_currentSource) {
      return;
    }
    _readCache.remember(_viewportKey, source, (
      query: _search.text,
      showGraph: _showGraph,
      fitGraph: _fitGraph,
      firstLane: _firstLane,
      laneSpacing: _laneSpacing,
      anchor: _anchor,
    ));
  }

  void _changeView(VoidCallback change) {
    setState(change);
    _rememberViewport();
  }

  List<MobileWorkspaceGitCommit> _filter(
    List<MobileWorkspaceGitCommit> commits,
  ) {
    final query = _search.text;
    if (!identical(_filteredSource, commits) || _filterText != query) {
      _filteredSource = commits;
      _filterText = query;
      _filtered = _searchIndex.filter(commits, query);
    }
    return _filtered;
  }

  void _resetGraph() {
    _graphSource = null;
    _graph = null;
    _graphBuilder = null;
    _historyRefs.clear();
    _filteredSource = null;
    _filtered = const [];
    _searchIndex.clear();
    _firstLane = 0;
  }

  bool _onScroll(
    ScrollNotification notification,
    MobileWorkspaceGitHistory history,
  ) {
    if (notification.depth != 0) return false;
    if (notification is UserScrollNotification) {
      _scrollingDown = notification.direction == ScrollDirection.reverse;
    }
    final down =
        notification is ScrollUpdateNotification &&
        (notification.dragDetails != null || _scrollingDown) &&
        (notification.scrollDelta ?? 0) > 0;
    final overscroll =
        notification is OverscrollNotification &&
        notification.dragDetails != null &&
        notification.overscroll > 0;
    if ((down || overscroll) &&
        notification.metrics.extentAfter <=
            (notification.metrics.viewportDimension * .8).clamp(320.0, 800.0)) {
      _schedulePrefetch(history);
    }
    if (notification is ScrollEndNotification) _scrollingDown = false;
    return false;
  }

  void _schedulePrefetch(MobileWorkspaceGitHistory history) {
    if (!_freshHistory ||
        _prefetchScheduled ||
        _loadingMore ||
        _loadMoreError != null ||
        history.nextCursor == null ||
        _search.text.trim().isNotEmpty) {
      return;
    }
    final generation = _generation;
    _prefetchScheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _prefetchScheduled = false;
      if (!mounted ||
          generation != _generation ||
          !_freshHistory ||
          _loadingMore ||
          _loadMoreError != null ||
          _search.text.trim().isNotEmpty ||
          ModalRoute.of(context)?.isCurrent == false ||
          !_scroll.hasClients) {
        return;
      }
      final position = _scroll.position;
      if (!position.hasContentDimensions ||
          position.extentAfter >
              (position.viewportDimension * .8).clamp(320.0, 800.0)) {
        return;
      }
      if (_extendedHistory != null && !identical(_extendedHistory, history)) {
        return;
      }
      unawaited(_loadMore(history));
    });
  }

  MobileGitGraphLayout _layout(List<MobileWorkspaceGitCommit> commits) {
    if (!identical(_graphSource, commits)) {
      final source = _displaySource;
      final saved = source == null
          ? null
          : _readCache.graphs.restore(_cacheKey, source, commits);
      if (saved != null) {
        _graphSource = commits;
        _graphBuilder = saved.builder;
        _graph = saved.layout;
        return saved.layout;
      }
      final previous = _graphSource;
      if (previous != null &&
          previous.isNotEmpty &&
          _graphBuilder != null &&
          commits.length > previous.length) {
        final added = commits.length - previous.length;
        var sameSuffix = true;
        for (var i = 0; i < previous.length; i++) {
          if (!identical(previous[i], commits[added + i])) {
            sameSuffix = false;
            break;
          }
        }
        if (sameSuffix &&
            _graphBuilder!.tryPrependLinearChain(commits.sublist(0, added))) {
          _graphSource = commits;
          _graph = _graphBuilder!.snapshot();
          if (source != null) {
            _readCache.graphs.remember(
              _cacheKey,
              source,
              commits,
              _graphBuilder!,
              _graph!,
            );
          }
          return _graph!;
        }
      }
      // appendMobileGitHistoryPage preserves original commit identities.
      // Reuse the frontier only for that verified append, never a new scope.
      var append =
          previous != null &&
          _graphBuilder != null &&
          previous.length < commits.length;
      if (append) {
        for (var i = 0; i < previous.length; i++) {
          if (!identical(previous[i], commits[i])) {
            append = false;
            break;
          }
        }
      }
      if (!append) _graphBuilder = MobileGitGraphBuilder();
      _graphBuilder!.append(append ? commits.skip(previous!.length) : commits);
      _graphSource = commits;
      _graph = _graphBuilder!.snapshot();
      if (source != null) {
        _readCache.graphs.remember(
          _cacheKey,
          source,
          commits,
          _graphBuilder!,
          _graph!,
        );
      }
    }
    return _graph!;
  }

  Widget _graphTile({
    required MobileGitGraphRow? row,
    required int firstLane,
    required int visibleLanes,
    required double spacing,
    required int maxOffset,
    required Widget child,
  }) {
    if (row == null) return child;
    final width = spacing * visibleLanes;
    return Stack(
      key: ValueKey('graph-${row.commitId}'),
      children: [
        Padding(
          padding: EdgeInsets.only(left: width + AleraTokens.space8),
          child: child,
        ),
        Positioned(
          left: AleraTokens.space8,
          width: width,
          top: 0,
          bottom: 0,
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onHorizontalDragStart: maxOffset == 0 ? null : (_) => _laneDrag = 0,
            onHorizontalDragUpdate: maxOffset == 0
                ? null
                : (details) {
                    _laneDrag -= details.delta.dx;
                    final steps = (_laneDrag / spacing).truncate();
                    if (steps == 0) return;
                    _laneDrag -= steps * spacing;
                    _changeView(
                      () =>
                          _firstLane = (_firstLane + steps).clamp(0, maxOffset),
                    );
                  },
            child: RepaintBoundary(
              child: MobileGitGraphGutter(
                row: row,
                firstLane: firstLane,
                visibleLanes: visibleLanes,
                spacing: spacing,
              ),
            ),
          ),
        ),
      ],
    );
  }

  @override
  void initState() {
    super.initState();
    _history = _loadInitial();
  }

  // The saved-ref resolver already validated this exact first page. Adopt it
  // synchronously when the connection is still current; no extra pending
  // frame or transient "previous history" banner for fresh data.
  Future<MobileWorkspaceGitHistory> _loadInitial() {
    final seed = widget.initialHistory;
    final source = ref
        .read(hostConnectionControllerProvider(widget.hostId))
        .asData
        ?.value;
    final key = _cacheKey;
    if (widget.initialRevalidation != null ||
        seed == null ||
        source == null ||
        !_matchesSeed(seed, key, source, _scope, _selectedBranch) ||
        _selectedTag != null) {
      return _fetch(initial: true);
    }
    final timing =
        widget.initialTiming ??
        ref.read(mobileGitHistoryPerfProvider)?.begin('historyOpen');
    _loadTiming = timing;
    _adoptViewport(source);
    _displayKey = key;
    _displaySource = source;
    _displayHistory = seed.history;
    _historyReady = true;
    timing?.dataReady(
      commits: seed.history.commits.length,
      refs: seed.history.refs.length,
    );
    return SynchronousFuture(seed.history);
  }

  bool _matchesSeed(
    MobileGitInitialHistory seed,
    MobileGitReadKey key,
    Object source,
    MobileGitBranchScope scope,
    MobileGitSelectedBranch? branch,
  ) =>
      seed.key == key &&
      identical(seed.source, source) &&
      !seed.history.unchanged &&
      seed.history.paged &&
      seed.history.branchScope == scope.wireName &&
      sameMobileGitBranch(branch, seed.history.selectedBranch) &&
      seed.history.selectedTag == null;

  @override
  void dispose() {
    _search.dispose();
    _scroll.dispose();
    super.dispose();
  }

  Future<MobileWorkspaceGitHistory> _fetch({bool initial = false}) async {
    final timing =
        (initial && _generation == 0 ? widget.initialTiming : null) ??
        ref
            .read(mobileGitHistoryPerfProvider)
            ?.begin(
              initial && _generation == 0 ? 'historyOpen' : 'historyReload',
            );
    _loadTiming = timing;
    final scope = _scope;
    final limit = _limit;
    final selectedBranch = _selectedBranch;
    final selectedTag = _selectedTag;
    final key = _cacheKey;
    final generation = _generation;
    var seed = initial && generation == 0 ? widget.initialHistory : null;
    final revalidation = seed == null ? null : widget.initialRevalidation;
    final knownSource = ref
        .read(hostConnectionControllerProvider(widget.hostId))
        .asData
        ?.value;
    _adoptViewport(knownSource);
    _historyReady = false;
    if (_displayKey != key || !identical(_displaySource, knownSource)) {
      _displayHistory = _peekHistory(key, knownSource);
      _displayKey = key;
      _displaySource = knownSource;
    }
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      if (!mounted || generation != _generation) {
        throw StateError('Git history request retired.');
      }
      if (!identical(_displaySource, client)) {
        _adoptViewport(client);
        _displayHistory = _peekHistory(key, client);
        _displayKey = key;
        _displaySource = client;
      }
      final previous = _displayHistory;
      // The resolver already completed this first page under the shared
      // cache token. Do not start a second read or publish its result again.
      if (revalidation != null) {
        seed = await revalidation;
        if (seed == null) {
          throw StateError('Saved Git branch could not be revalidated.');
        }
      }
      if (seed != null &&
          (!_matchesSeed(seed, key, client, scope, selectedBranch) ||
              selectedTag != null)) {
        throw StateError('Saved Git history connection or scope changed.');
      }
      final result = seed != null
          ? seed.history
          : await timing.timeShared(
              () => _readCache.load<MobileWorkspaceGitHistory>(
                key,
                client,
                () async {
                  final history = await timing.timeClient(
                    () =>
                        previous != null &&
                            previous.snapshot != null &&
                            client.supportsWorkspaceGitHistoryPaging
                        ? client.refreshWorkspaceGitHistorySnapshot(
                            widget.workspaceId,
                            previous: previous,
                            limit: limit,
                          )
                        : selectedTag != null
                        ? client.loadWorkspaceGitTagHistoryPage(
                            widget.workspaceId,
                            tag: selectedTag,
                            limit: limit,
                          )
                        : client.supportsWorkspaceGitHistoryPaging
                        ? client.loadWorkspaceGitHistoryPage(
                            widget.workspaceId,
                            scope: scope,
                            selectedBranch: selectedBranch,
                            limit: limit,
                          )
                        : scope == MobileGitBranchScope.head
                        ? client.loadWorkspaceGitHistory(
                            widget.workspaceId,
                            limit: limit,
                          )
                        : client.loadWorkspaceGitBranchHistory(
                            widget.workspaceId,
                            scope: scope,
                            limit: limit,
                          ),
                  );
                  if (history.unchanged ||
                      history.branchScope != scope.wireName ||
                      !sameMobileGitBranch(
                        selectedBranch,
                        history.selectedBranch,
                      ) ||
                      !sameMobileGitTag(selectedTag, history.selectedTag)) {
                    throw StateError('Git history scope changed.');
                  }
                  return reuseMobileGitHistoryRows(previous, history);
                },
                joinInitial: initial,
              ),
            );
      if (!mounted ||
          generation != _generation ||
          key != _cacheKey ||
          !identical(
            ref
                .read(hostConnectionControllerProvider(widget.hostId))
                .asData
                ?.value,
            client,
          )) {
        throw StateError('Git history connection changed.');
      }
      // Reuse unchanged immutable commit rows and graph layout. Never treat
      // the unvalidated tail of an older paged snapshot as a fresh cursor.
      // The cache loader already reused immutable rows. Keep its exact
      // published object so only that base may extend the shared cache.
      final fresh = result;
      _displayHistory = fresh;
      _displayKey = key;
      _displaySource = client;
      _historyReady = true;
      if (_comparisonBase != null &&
          !fresh.commits.any((commit) => commit.id == _comparisonBase)) {
        _comparisonBase = null;
      }
      timing?.dataReady(commits: fresh.commits.length, refs: fresh.refs.length);
      return fresh;
    } on Object catch (error, trace) {
      // The saved-ref parent owns failures during preview revalidation.
      // A local/remote identity change remounts the child and continues
      // the same timing attempt, rather than reporting a false failure.
      if (revalidation == null) timing?.fail();
      _logger.warning('Could not load mobile Git history', error, trace);
      rethrow;
    }
  }

  Future<void> _refresh() async {
    if (!mounted) return;
    late Future<MobileWorkspaceGitHistory> next;
    setState(() {
      _generation++;
      _extendedHistory = null;
      _loadingMore = false;
      _loadMoreError = null;
      next = _fetch();
      _history = next;
    });
    try {
      await next;
    } on Object {
      // Keep a matching prior snapshot visible, but disable its operations.
    }
  }

  void _selectScope(MobileGitBranchScope scope) {
    if (scope == _scope && _selectedBranch == null && _selectedTag == null) {
      return;
    }
    setState(() {
      _scope = scope;
      _resetGraph();
      _selectedBranch = null;
      _selectedTag = null;
      _extendedHistory = null;
      _generation++;
      _loadingMore = false;
      _loadMoreError = null;
      _comparisonBase = null;
      _firstLane = 0;
      _limit = 60;
      _history = _fetch(initial: true);
    });
  }

  String _scopeLabel(BuildContext context) => _selectedTag != null
      ? mobileText(context, 'Tag: {name}', {'name': _selectedTag!.name})
      : _selectedBranch?.name ?? mobileText(context, _scope.label);

  Future<void> _loadMore(MobileWorkspaceGitHistory history) async {
    final cursor = history.nextCursor;
    if (cursor == null ||
        _loadingMore ||
        !_freshHistory ||
        !identical(_displayHistory, history)) {
      return;
    }
    final generation = _generation;
    final scope = _scope;
    final selectedBranch = _selectedBranch;
    final selectedTag = _selectedTag;
    setState(() {
      _loadingMore = true;
      _loadMoreError = null;
    });
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      if (!mounted ||
          generation != _generation ||
          !_freshHistory ||
          !identical(_displaySource, client)) {
        return;
      }
      final combined = await _readCache.extend(
        _cacheKey,
        client,
        history,
        () async {
          final page = selectedTag != null
              ? await client.loadWorkspaceGitTagHistoryPage(
                  widget.workspaceId,
                  tag: selectedTag,
                  cursor: cursor,
                  limit: 100,
                )
              : await client.loadWorkspaceGitHistoryPage(
                  widget.workspaceId,
                  scope: scope,
                  selectedBranch: selectedBranch,
                  cursor: cursor,
                  limit: 100,
                );
          return appendMobileGitHistoryPage(history, page);
        },
        pageIdentity: (cursor.offset, cursor.fingerprint, 100),
      );
      if (!mounted ||
          _generation != generation ||
          !_freshHistory ||
          !identical(_displaySource, client)) {
        return;
      }
      setState(() {
        _extendedHistory = combined;
        _displayHistory = combined;
      });
    } on Object catch (error, trace) {
      _logger.warning('Could not extend Git history', error, trace);
      if (mounted && _generation == generation) {
        setState(() => _loadMoreError = 'Could not load more: $error');
      }
    } finally {
      if (mounted && _generation == generation) {
        setState(() => _loadingMore = false);
      }
    }
  }

  Future<void> _chooseBranch() async {
    if (_choosingBranch) return;
    final generation = _generation;
    setState(() => _choosingBranch = true);
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      // An already verified full All-branches history includes the inventory.
      // Avoid a second RPC in that common Git Graph -> Browse branch flow.
      final current = _displayHistory;
      final catalog =
          _freshHistory &&
              identical(_displaySource, client) &&
              _scope == MobileGitBranchScope.all &&
              _selectedBranch == null &&
              _selectedTag == null &&
              current != null
          ? current
          : await client.loadWorkspaceGitHistoryPage(
              widget.workspaceId,
              scope: MobileGitBranchScope.all,
              limit: 1,
            );
      if (!mounted ||
          _generation != generation ||
          !identical(
            ref
                .read(hostConnectionControllerProvider(widget.hostId))
                .asData
                ?.value,
            client,
          )) {
        return;
      }
      final selected = await showModalBottomSheet<MobileGitSelectedBranch>(
        context: context,
        isScrollControlled: true,
        useSafeArea: true,
        builder: (_) => _GitHistoryBranchPicker(
          refs: catalog.refs,
          selected: _selectedBranch,
        ),
      );
      if (!mounted ||
          _generation != generation ||
          selected == null ||
          !identical(
            ref
                .read(hostConnectionControllerProvider(widget.hostId))
                .asData
                ?.value,
            client,
          )) {
        return;
      }
      setState(() {
        _scope = MobileGitBranchScope.all;
        _resetGraph();
        _selectedBranch = selected;
        _selectedTag = null;
        _comparisonBase = null;
        _firstLane = 0;
        _limit = 60;
        _generation++;
        _extendedHistory = null;
        _loadingMore = false;
        _loadMoreError = null;
        _history = _fetch(initial: true);
      });
    } on Object catch (error, trace) {
      _logger.warning('Could not list Git branches', error, trace);
      if (mounted && _generation == generation) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: MobileText(
              'Could not list branches: {error}',
              values: {'error': error},
            ),
          ),
        );
      }
    } finally {
      if (mounted) setState(() => _choosingBranch = false);
    }
  }

  void _showDetails(MobileWorkspaceGitCommit commit) {
    final sha = commit.id;
    showDialog<void>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(
          commit.summary.isEmpty
              ? mobileText(context, '(no subject)')
              : commit.summary,
        ),
        content: SizedBox(
          width: 560,
          child: SingleChildScrollView(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: <Widget>[
                SelectableText(commit.message),
                const SizedBox(height: 12),
                SelectableText(
                  mobileText(context, 'Commit: {sha}', {'sha': sha}),
                ),
                MobileText(
                  'Author: {author}',
                  values: {'author': commit.author},
                ),
                MobileText(
                  'Date: {date}',
                  values: {'date': _commitDate(commit.timestamp)},
                ),
                if (commit.parents.isNotEmpty)
                  SelectableText(
                    mobileText(context, 'Parents: {parents}', {
                      'parents': commit.parents.join(', '),
                    }),
                  ),
              ],
            ),
          ),
        ),
        actions: <Widget>[
          if (_freshHistory &&
              ref
                      .read(hostConnectionControllerProvider(widget.hostId))
                      .value
                      ?.supportsWorkspaceGitCompare ==
                  true)
            TextButton(
              onPressed: () {
                Navigator.of(context).pop();
                _openComparison(
                  commit.parents.isEmpty ? null : commit.parents.first,
                  commit.id,
                );
              },
              child: const MobileText('Changes'),
            ),
          TextButton.icon(
            icon: const Icon(Icons.copy_outlined),
            label: const MobileText('Copy SHA'),
            onPressed: () {
              Clipboard.setData(ClipboardData(text: sha));
              Navigator.of(context).pop();
            },
          ),
          FilledButton(
            onPressed: () => Navigator.of(context).pop(),
            child: const MobileText('Close'),
          ),
        ],
      ),
    );
  }

  void _openComparison(String? base, String target) {
    if (!_freshHistory ||
        _displayHistory?.commits.any((row) => row.id == target) != true) {
      return;
    }
    Navigator.of(context).push(
      MaterialPageRoute<void>(
        builder: (_) => WorkspaceGitCompareScreen(
          hostId: widget.hostId,
          workspaceId: widget.workspaceId,
          baseCommit: base,
          targetCommit: target,
          includeBranches:
              _selectedTag == null && _scope != MobileGitBranchScope.head,
          selectedTag: _selectedTag,
        ),
      ),
    );
  }

  Future<void> _replay(
    MobileWorkspaceGitCommit commit,
    MobileGitIntegrationAction action,
  ) async {
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => WorkspaceGitIntegrationScreen(
          hostId: widget.hostId,
          workspaceId: widget.workspaceId,
          target: MobileGitIntegrationTarget(
            action: action,
            oid: commit.id,
            label: commit.summary.isEmpty ? commit.id : commit.summary,
            parents: commit.parents,
          ),
        ),
      ),
    );
    if (mounted) _refresh();
  }

  Future<void> _openCheckout([MobileWorkspaceGitCommit? commit]) async {
    await Navigator.of(context).push<bool>(
      MaterialPageRoute(
        builder: (_) => WorkspaceGitCheckoutScreen(
          hostId: widget.hostId,
          workspaceId: widget.workspaceId,
          targetOid: commit?.id,
          targetLabel: commit?.summary,
        ),
      ),
    );
    if (mounted) await _refresh();
  }

  Future<void> _openRefs(
    MobileGitRefMode mode, [
    MobileWorkspaceGitCommit? commit,
  ]) async {
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => WorkspaceGitRefsScreen(
          hostId: widget.hostId,
          workspaceId: widget.workspaceId,
          mode: mode,
          targetOid: commit?.id,
          targetLabel: commit?.summary,
        ),
      ),
    );
    if (mounted) _refresh();
  }

  void _handleHistoryAction(
    _GitHistoryAction action,
    MobileWorkspaceGitCommit commit,
  ) {
    if (!_freshHistory ||
        _displayHistory?.commits.any((row) => identical(row, commit)) != true) {
      return;
    }
    switch (action) {
      case _GitHistoryAction.checkout:
        unawaited(_openCheckout(commit));
      case _GitHistoryAction.cherryPick:
        unawaited(_replay(commit, MobileGitIntegrationAction.cherryPick));
      case _GitHistoryAction.revert:
        unawaited(_replay(commit, MobileGitIntegrationAction.revert));
      case _GitHistoryAction.createTag:
        unawaited(_openRefs(MobileGitRefMode.tags, commit));
      case _GitHistoryAction.createBranch:
        unawaited(_openRefs(MobileGitRefMode.branch, commit));
      case _GitHistoryAction.createWorktree:
        unawaited(_openRefs(MobileGitRefMode.worktree, commit));
      case _GitHistoryAction.mergeCommit:
        unawaited(_replay(commit, MobileGitIntegrationAction.mergeCommit));
      case _GitHistoryAction.rebaseCommit:
        unawaited(_replay(commit, MobileGitIntegrationAction.rebaseCommit));
      case _GitHistoryAction.reset:
        unawaited(_replay(commit, MobileGitIntegrationAction.reset));
      case _GitHistoryAction.dropCommit:
        unawaited(_replay(commit, MobileGitIntegrationAction.dropCommit));
      case _GitHistoryAction.copySubject:
        unawaited(Clipboard.setData(ClipboardData(text: commit.summary)));
      case _GitHistoryAction.archive:
        unawaited(
          Navigator.of(context).push<void>(
            MaterialPageRoute(
              builder: (_) => WorkspaceGitArchiveScreen(
                hostId: widget.hostId,
                workspaceId: widget.workspaceId,
                targetOid: commit.id,
                targetLabel: commit.summary.isEmpty
                    ? commit.id
                    : commit.summary,
                tag: _selectedTag,
              ),
            ),
          ),
        );
      case _GitHistoryAction.details:
        _showDetails(commit);
      case _GitHistoryAction.changes:
        _openComparison(
          commit.parents.isEmpty ? null : commit.parents.first,
          commit.id,
        );
      case _GitHistoryAction.selectBase:
        setState(() => _comparisonBase = commit.id);
      case _GitHistoryAction.compareWithBase:
        final base = _comparisonBase;
        if (base != null) _openComparison(base, commit.id);
    }
  }

  @override
  Widget build(BuildContext context) {
    final client = ref
        .watch(hostConnectionControllerProvider(widget.hostId))
        .asData
        ?.value;
    final supportsBranches = client?.supportsWorkspaceGitBranchHistory == true;
    final supportsPaging = client?.supportsWorkspaceGitHistoryPaging == true;
    final canIntegrate =
        !widget.readOnly && client?.supportsWorkspaceGitIntegrate == true;
    final canCommitActions =
        canIntegrate && client?.supportsWorkspaceGitCommitActions == true;
    final canHistoryMutate =
        canCommitActions && client?.supportsWorkspaceGitHistoryMutate == true;
    final canArchive =
        canCommitActions && client?.supportsWorkspaceGitArchive == true;
    final canCompare =
        client?.supportsWorkspaceGitCompare == true &&
        (_scope == MobileGitBranchScope.head || supportsBranches);
    return Scaffold(
      primary: !widget.embedded,
      appBar: AppBar(
        primary: !widget.embedded,
        automaticallyImplyLeading: !widget.embedded,
        title: Text(
          mobileText(context, 'History: {name}', {
            'name': widget.workspaceName,
          }),
          overflow: TextOverflow.ellipsis,
        ),
        actions: <Widget>[
          if (canCommitActions)
            IconButton(
              tooltip: mobileText(context, 'Manage Git tags'),
              icon: const Icon(Icons.sell_outlined),
              onPressed: () => _openRefs(MobileGitRefMode.tags),
            ),
          if (supportsPaging)
            IconButton(
              tooltip: mobileText(context, 'Browse a branch'),
              icon: const Icon(Icons.manage_search),
              onPressed: _choosingBranch ? null : _chooseBranch,
            ),
          IconButton(
            tooltip: mobileText(
              context,
              _showGraph ? 'Show commit list' : 'Show Git Graph',
            ),
            icon: Icon(
              _showGraph ? Icons.view_list : Icons.account_tree_outlined,
            ),
            onPressed: () => _changeView(() => _showGraph = !_showGraph),
          ),
          IconButton(
            tooltip: mobileText(context, 'Refresh Git History'),
            icon: const Icon(Icons.refresh),
            onPressed: _refresh,
          ),
        ],
        bottom: supportsBranches
            ? PreferredSize(
                preferredSize: const Size.fromHeight(AleraTokens.minTapTarget),
                child: SizedBox(
                  height: AleraTokens.minTapTarget,
                  child: SingleChildScrollView(
                    key: const ValueKey('git-scope-toolbar'),
                    scrollDirection: Axis.horizontal,
                    padding: const EdgeInsets.symmetric(
                      horizontal: AleraTokens.spaceSm,
                    ),
                    child: Row(
                      children: [
                        for (final scope in MobileGitBranchScope.values)
                          Padding(
                            padding: const EdgeInsets.only(
                              right: AleraTokens.space4,
                            ),
                            child: Tooltip(
                              message: mobileText(context, scope.label),
                              child: ChoiceChip(
                                label: MobileText(switch (scope) {
                                  MobileGitBranchScope.head => 'HEAD',
                                  MobileGitBranchScope.all => 'All',
                                  MobileGitBranchScope.local => 'Local',
                                  MobileGitBranchScope.remote => 'Remote',
                                  MobileGitBranchScope.favorites => 'Favorites',
                                }),
                                selected:
                                    scope == _scope &&
                                    _selectedBranch == null &&
                                    _selectedTag == null,
                                showCheckmark: false,
                                onSelected: (_) => _selectScope(scope),
                              ),
                            ),
                          ),
                      ],
                    ),
                  ),
                ),
              )
            : null,
      ),
      body: SafeArea(
        child: FutureBuilder<MobileWorkspaceGitHistory>(
          future: _history,
          builder: (context, snapshot) {
            final history =
                client != null &&
                    identical(client, _displaySource) &&
                    _displayKey == _cacheKey
                ? _displayHistory
                : null;
            final fresh =
                _freshHistory &&
                snapshot.connectionState == ConnectionState.done &&
                !snapshot.hasError;
            if (history == null &&
                snapshot.connectionState != ConnectionState.done) {
              return const Center(child: CircularProgressIndicator());
            }
            if (history == null && (snapshot.hasError || !fresh)) {
              return Center(
                child: Padding(
                  padding: AleraTokens.contentPadding,
                  child: Text(
                    snapshot.hasError
                        ? mobileText(
                            context,
                            'Could not read commit history: {error}',
                            {'error': snapshot.error},
                          )
                        : mobileText(
                            context,
                            'Host connection changed. Refresh Git history.',
                          ),
                  ),
                ),
              );
            }
            if (history == null) {
              return const Center(child: CircularProgressIndicator());
            }
            final canCheckout =
                fresh && !widget.readOnly && history.checkoutSupported;
            final detached = history.detachedHead;
            final commits = _filter(history.commits);
            _historyRefs.update(history);
            final unloadedRefs = _historyRefs.unloaded;
            final hasMore =
                history.truncated ?? history.commits.length >= _limit;
            final searching = _search.text.trim().isNotEmpty;
            final graph = _showGraph && !searching
                ? _layout(history.commits)
                : const MobileGitGraphLayout(
                    rows: [],
                    laneCount: 0,
                    continuingLanes: 0,
                  );
            final showGraph =
                _showGraph &&
                !searching &&
                graph.valid &&
                graph.rows.isNotEmpty;
            final gutterBudget = MediaQuery.sizeOf(context).width * .34;
            final spacing = _fitGraph && graph.laneCount > 0
                ? (gutterBudget / graph.laneCount).clamp(4.0, 16.0)
                : _laneSpacing;
            final visibleLanes = math.min(
              graph.laneCount,
              math.max(1, (gutterBudget / spacing).floor()),
            );
            final maxOffset = math.max(0, graph.laneCount - visibleLanes);
            final firstLane = _firstLane.clamp(0, maxOffset);
            // Unfiltered history and topology use the same immutable order.
            // Avoid constructing a commit-to-row map on every interaction.
            final header = <Widget>[
              if (!fresh) ...[
                if (!snapshot.hasError) const LinearProgressIndicator(),
                Padding(
                  padding: AleraTokens.contentPadding,
                  child: MobileText(
                    snapshot.hasError
                        ? 'Previous history · Refresh to enable actions.'
                        : 'Showing previous history · Updating…',
                  ),
                ),
              ],
              if (detached)
                ListTile(
                  leading: const Icon(Icons.commit),
                  title: const MobileText('Detached HEAD'),
                  subtitle: const MobileText(
                    'Original workspace branch remains registered.',
                  ),
                  trailing: canCheckout
                      ? TextButton(
                          onPressed: () => _openCheckout(),
                          child: const MobileText('Restore'),
                        )
                      : null,
                ),
              if (widget.scopeNotice case final String notice)
                Padding(
                  padding: AleraTokens.contentPadding,
                  child: Text(
                    notice,
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
                ),
              Padding(
                padding: AleraTokens.contentPadding,
                child: Text(
                  _scope == MobileGitBranchScope.head
                      ? mobileText(
                          context,
                          'Branch: {branch} · latest {count} commits',
                          {
                            'branch': history.branch,
                            'count': history.commits.length,
                          },
                        )
                      : mobileText(
                          context,
                          '{scope} · {refs} refs · {count} commits',
                          {
                            'scope': _scopeLabel(context),
                            'refs': history.refs.length,
                            'count': history.commits.length,
                          },
                        ),
                  style: Theme.of(context).textTheme.bodySmall,
                ),
              ),
              if (_scope != MobileGitBranchScope.head &&
                  history.refs.isNotEmpty)
                Padding(
                  padding: AleraTokens.contentPadding,
                  child: Text(
                    mobileText(
                      context,
                      'Branch tips outside loaded history: {count}. Remote refs are local snapshots, not fetched live.',
                      {'count': unloadedRefs},
                    ),
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
                ),
              Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: AleraTokens.space12,
                ),
                child: AleraSearchField(
                  controller: _search,
                  hintText: mobileText(context, 'Search commits, author, SHA'),
                  dense: true,
                  onChanged: (_) => _changeView(() {
                    _anchor = mobileGitHistoryTop;
                  }),
                ),
              ),
              if (_search.text.trim().isNotEmpty)
                Padding(
                  padding: AleraTokens.contentPadding,
                  child: Text(
                    mobileText(context, '{count} / {total} loaded commits', {
                      'count': commits.length,
                      'total': history.commits.length,
                    }),
                  ),
                ),
              if (_showGraph && searching)
                const Padding(
                  padding: AleraTokens.contentPadding,
                  child: MobileText(
                    'Search results use list view to preserve graph topology.',
                  ),
                )
              else if (_showGraph && !graph.valid)
                Padding(
                  padding: AleraTokens.contentPadding,
                  child: Text(
                    graph.tooWide
                        ? 'Graph exceeds the mobile rendering budget. Commit list is still available.'
                        : 'Graph unavailable: history is not in topological order.',
                  ),
                )
              else if (showGraph)
                Padding(
                  padding: const EdgeInsets.symmetric(
                    horizontal: AleraTokens.space12,
                  ),
                  child: Row(
                    children: [
                      Expanded(
                        child: Text(
                          mobileText(context, '{scope} graph · {count} lanes', {
                            'scope': _scope == MobileGitBranchScope.head
                                ? 'HEAD'
                                : _scopeLabel(context),
                            'count': graph.laneCount,
                          }),
                          style: Theme.of(context).textTheme.bodySmall,
                        ),
                      ),
                      if (maxOffset > 0) ...[
                        IconButton(
                          tooltip: mobileText(context, 'Previous graph lanes'),
                          icon: const Icon(Icons.chevron_left),
                          onPressed: firstLane == 0
                              ? null
                              : () => _changeView(
                                  () => _firstLane = math.max(
                                    0,
                                    firstLane - visibleLanes,
                                  ),
                                ),
                        ),
                        Text('${firstLane + 1}-${firstLane + visibleLanes}'),
                        IconButton(
                          tooltip: mobileText(context, 'Next graph lanes'),
                          icon: const Icon(Icons.chevron_right),
                          onPressed: firstLane == maxOffset
                              ? null
                              : () => _changeView(
                                  () => _firstLane = math.min(
                                    maxOffset,
                                    firstLane + visibleLanes,
                                  ),
                                ),
                        ),
                      ],
                    ],
                  ),
                ),
              if (showGraph && graph.laneCount > 1)
                Padding(
                  padding: const EdgeInsets.symmetric(
                    horizontal: AleraTokens.space12,
                  ),
                  child: Row(
                    children: [
                      IconButton(
                        tooltip: mobileText(context, 'Zoom out graph'),
                        icon: const Icon(Icons.remove),
                        onPressed: spacing <= 4
                            ? null
                            : () => _changeView(() {
                                _fitGraph = false;
                                _laneSpacing = math.max(4, spacing - 2);
                              }),
                      ),
                      TextButton(
                        onPressed: () => _changeView(() {
                          _fitGraph = true;
                          _firstLane = 0;
                        }),
                        child: const MobileText('Fit'),
                      ),
                      IconButton(
                        tooltip: mobileText(context, 'Zoom in graph'),
                        icon: const Icon(Icons.add),
                        onPressed: spacing >= 16
                            ? null
                            : () => _changeView(() {
                                _fitGraph = false;
                                _laneSpacing = math.min(16, spacing + 2);
                              }),
                      ),
                      Expanded(
                        child: Text(
                          maxOffset > 0
                              ? mobileText(context, 'Swipe graph to pan')
                              : mobileText(context, '{count} lanes visible', {
                                  'count': graph.laneCount,
                                }),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: Theme.of(context).textTheme.bodySmall,
                        ),
                      ),
                    ],
                  ),
                ),
              if (fresh && canCompare && _comparisonBase != null)
                ListTile(
                  leading: const Icon(Icons.compare_arrows),
                  title: MobileText(
                    'Compare from {sha}',
                    values: {'sha': _shortSha(_comparisonBase!)},
                  ),
                  subtitle: const MobileText(
                    'Choose another commit and select Compare.',
                  ),
                  trailing: TextButton(
                    onPressed: () => setState(() => _comparisonBase = null),
                    child: const MobileText('Clear'),
                  ),
                ),
              if (history.commits.isEmpty)
                const ListTile(
                  leading: Icon(Icons.history),
                  title: MobileText('No commits'),
                ),
              if (history.commits.isNotEmpty && commits.isEmpty)
                const ListTile(title: MobileText('No matching loaded commits')),
            ];
            final footer = <Widget>[
              if (showGraph && graph.continuingLanes > 0)
                Padding(
                  padding: AleraTokens.contentPadding,
                  child: Text(
                    mobileText(
                      context,
                      '{count} graph lanes continue beyond loaded history.',
                      {'count': graph.continuingLanes},
                    ),
                  ),
                ),
              if (history.paged && history.nextCursor != null)
                ListTile(
                  leading: _loadingMore
                      ? const SizedBox.square(
                          dimension: 20,
                          child: CircularProgressIndicator(strokeWidth: 2),
                        )
                      : const Icon(Icons.expand_more),
                  title: MobileText(
                    _loadingMore
                        ? 'Loading more commits…'
                        : 'Load next 100 commits',
                  ),
                  onTap: !fresh || _loadingMore
                      ? null
                      : () => _loadMore(history),
                ),
              if (_loadMoreError != null)
                Padding(
                  padding: AleraTokens.contentPadding,
                  child: Text(
                    _loadMoreError!,
                    style: TextStyle(
                      color: Theme.of(context).colorScheme.error,
                    ),
                  ),
                ),
              if (history.paged && history.nextCursor == null && hasMore)
                const Padding(
                  padding: AleraTokens.contentPadding,
                  child: MobileText(
                    'Reached the mobile limit of 1,000 commits.',
                  ),
                ),
              if (!history.paged && _limit < 100 && hasMore)
                ListTile(
                  leading: const Icon(Icons.expand_more),
                  title: const MobileText('Show up to 100 commits'),
                  onTap: !fresh
                      ? null
                      : () {
                          _limit = 100;
                          _refresh();
                        },
                ),
              if (!history.paged && _limit == 100 && hasMore)
                const Padding(
                  padding: AleraTokens.contentPadding,
                  child: MobileText('Showing the latest 100 commits.'),
                ),
            ];
            final viewportKey = _viewportKey;
            final commitTextMetrics = MobileGitHistoryCommitTextMetrics.measure(
              context,
            );
            final timing = _loadTiming;
            if (timing != null && !timing.finished) {
              WidgetsBinding.instance.addPostFrameCallback((_) {
                if (mounted &&
                    identical(_loadTiming, timing) &&
                    identical(_displayHistory, history) &&
                    _currentSource &&
                    _displayKey == _cacheKey &&
                    (!fresh || _freshHistory)) {
                  timing.frame(fresh: fresh);
                }
              });
            }
            return RefreshIndicator(
              onRefresh: _refresh,
              child: MobileGitHistoryList(
                key: ValueKey((viewportKey, client)),
                controller: _scroll,
                commits: commits,
                headers: header,
                footers: footer,
                initialAnchor: _anchor,
                query: _search.text,
                onAnchorChanged: (anchor) {
                  if (!mounted ||
                      viewportKey != _viewportKey ||
                      !identical(client, _viewportSource) ||
                      !_currentSource) {
                    return;
                  }
                  _anchor = anchor;
                  _rememberViewport();
                },
                onNotification: (notification) =>
                    _onScroll(notification, history),
                prototype: Padding(
                  padding: EdgeInsets.only(
                    left: showGraph
                        ? spacing * visibleLanes + AleraTokens.space8
                        : 0,
                  ),
                  child: ListTile(
                    leading: showGraph ? null : const Icon(Icons.commit),
                    title: MobileGitHistoryCommitText(
                      metrics: commitTextMetrics,
                      reference: _historyRefs.hasRefs
                          ? const MobileGitRefLabel('Ref', 'Ref')
                          : null,
                      subject: 'Commit\nCommit',
                      identity: '00000000 · Author',
                      date: 'Date',
                    ),
                    trailing: const SizedBox.square(
                      dimension: AleraTokens.minTapTarget,
                    ),
                  ),
                ),
                rowBuilder: (context, rowIndex) {
                  final commit = commits[rowIndex];
                  return _graphTile(
                    row: showGraph ? graph.rows[rowIndex] : null,
                    firstLane: firstLane,
                    visibleLanes: visibleLanes,
                    spacing: spacing,
                    maxOffset: maxOffset,
                    child: ListTile(
                      key: ValueKey<String>(commit.id),
                      leading: showGraph ? null : const Icon(Icons.commit),
                      title: MobileGitHistoryCommitText(
                        metrics: commitTextMetrics,
                        reference: _historyRefs.labelFor(commit.id),
                        subject: commit.summary.isEmpty
                            ? mobileText(context, '(no subject)')
                            : commit.summary,
                        identity: '${_shortSha(commit.id)} · ${commit.author}',
                        date: _compactCommitDate(context, commit.timestamp),
                      ),
                      trailing:
                          fresh && (canCompare || canIntegrate || canCheckout)
                          ? PopupMenuButton<_GitHistoryAction>(
                              tooltip: mobileText(
                                context,
                                'Git commit actions',
                              ),
                              onSelected: (action) =>
                                  _handleHistoryAction(action, commit),
                              itemBuilder: (_) =>
                                  <PopupMenuEntry<_GitHistoryAction>>[
                                    const PopupMenuItem(
                                      value: _GitHistoryAction.details,
                                      child: MobileText('Commit details'),
                                    ),
                                    if (canCheckout)
                                      const PopupMenuItem(
                                        value: _GitHistoryAction.checkout,
                                        child: MobileText(
                                          'Checkout commit (Detached HEAD)',
                                        ),
                                      ),
                                    if (canIntegrate && !detached)
                                      const PopupMenuItem(
                                        value: _GitHistoryAction.cherryPick,
                                        child: MobileText(
                                          'Cherry-pick into current branch',
                                        ),
                                      ),
                                    if (canCommitActions && !detached) ...[
                                      const PopupMenuItem(
                                        value: _GitHistoryAction.revert,
                                        child: MobileText('Revert commit'),
                                      ),
                                      const PopupMenuItem(
                                        value: _GitHistoryAction.createBranch,
                                        child: MobileText(
                                          'Create branch at commit',
                                        ),
                                      ),
                                      const PopupMenuItem(
                                        value: _GitHistoryAction.createTag,
                                        child: MobileText(
                                          'Create tag at commit',
                                        ),
                                      ),
                                      const PopupMenuItem(
                                        value: _GitHistoryAction.createWorktree,
                                        child: MobileText(
                                          'Create worktree at commit',
                                        ),
                                      ),
                                    ],
                                    if (canHistoryMutate && !detached) ...[
                                      const PopupMenuItem(
                                        value: _GitHistoryAction.mergeCommit,
                                        child: MobileText('Merge this commit'),
                                      ),
                                      const PopupMenuItem(
                                        value: _GitHistoryAction.rebaseCommit,
                                        child: MobileText(
                                          'Rebase onto this commit',
                                        ),
                                      ),
                                      const PopupMenuItem(
                                        value: _GitHistoryAction.reset,
                                        child: MobileText(
                                          'Reset to this commit',
                                        ),
                                      ),
                                      if (commit.parents.length == 1)
                                        const PopupMenuItem(
                                          value: _GitHistoryAction.dropCommit,
                                          child: MobileText('Drop commit'),
                                        ),
                                      const PopupMenuItem(
                                        value: _GitHistoryAction.copySubject,
                                        child: MobileText(
                                          'Copy commit subject',
                                        ),
                                      ),
                                    ],
                                    if (canArchive)
                                      const PopupMenuItem(
                                        value: _GitHistoryAction.archive,
                                        child: MobileText('Export archive'),
                                      ),
                                    if (canCompare)
                                      const PopupMenuItem(
                                        value: _GitHistoryAction.changes,
                                        child: MobileText(
                                          'Changes in this commit',
                                        ),
                                      ),
                                    if (canCompare)
                                      const PopupMenuItem(
                                        value: _GitHistoryAction.selectBase,
                                        child: MobileText(
                                          'Select as comparison base',
                                        ),
                                      ),
                                    if (canCompare &&
                                        _comparisonBase != null &&
                                        _comparisonBase != commit.id)
                                      const PopupMenuItem(
                                        value:
                                            _GitHistoryAction.compareWithBase,
                                        child: MobileText(
                                          'Compare with selected base',
                                        ),
                                      ),
                                  ],
                            )
                          : const SizedBox.square(
                              dimension: AleraTokens.minTapTarget,
                              child: Icon(Icons.chevron_right),
                            ),
                      onTap: () => _showDetails(commit),
                      onLongPress: fresh && canCompare
                          ? () => setState(() => _comparisonBase = commit.id)
                          : null,
                    ),
                  );
                },
              ),
            );
          },
        ),
      ),
    );
  }

  String _shortSha(String sha) => sha.length > 8 ? sha.substring(0, 8) : sha;

  String _compactCommitDate(BuildContext context, int seconds) {
    final date = DateTime.fromMillisecondsSinceEpoch(seconds * 1000).toLocal();
    final localizations = MaterialLocalizations.of(context);
    final day = localizations.formatCompactDate(date);
    final time = localizations.formatTimeOfDay(
      TimeOfDay.fromDateTime(date),
      alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context),
    );
    return '$day $time';
  }

  String _commitDate(int seconds) =>
      DateTime.fromMillisecondsSinceEpoch(seconds * 1000).toLocal().toString();
}

class _GitHistoryBranchPicker extends StatefulWidget {
  const _GitHistoryBranchPicker({required this.refs, required this.selected});
  final List<MobileWorkspaceGitRef> refs;
  final MobileGitSelectedBranch? selected;

  @override
  State<_GitHistoryBranchPicker> createState() =>
      _GitHistoryBranchPickerState();
}

class _GitHistoryBranchPickerState extends State<_GitHistoryBranchPicker> {
  String _query = '';

  @override
  Widget build(BuildContext context) {
    final query = _query.trim().toLowerCase();
    final matches =
        widget.refs
            .where((reference) => reference.name.toLowerCase().contains(query))
            .toList()
          ..sort((a, b) {
            final favorite = (b.favorite ? 1 : 0).compareTo(a.favorite ? 1 : 0);
            if (favorite != 0) return favorite;
            final kind = (a.remote ? 1 : 0).compareTo(b.remote ? 1 : 0);
            return kind != 0 ? kind : a.name.compareTo(b.name);
          });
    return SizedBox(
      height: MediaQuery.sizeOf(context).height * 0.78,
      child: Column(
        children: [
          Padding(
            padding: AleraTokens.contentPadding,
            child: AleraSearchField(
              hintText: mobileText(context, 'Find local or remote branch'),
              dense: true,
              onChanged: (value) => setState(() => _query = value),
            ),
          ),
          Padding(
            padding: AleraTokens.contentPadding,
            child: MobileText(
              '{count} branches',
              values: {'count': matches.length},
            ),
          ),
          Expanded(
            child: matches.isEmpty
                ? const Center(child: MobileText('No matching branches'))
                : ListView.builder(
                    itemCount: matches.length,
                    itemBuilder: (context, index) {
                      final reference = matches[index];
                      final branch = MobileGitSelectedBranch(
                        name: reference.name,
                        remote: reference.remote,
                      );
                      return ListTile(
                        leading: Icon(
                          reference.favorite
                              ? Icons.star
                              : reference.remote
                              ? Icons.cloud_outlined
                              : Icons.account_tree_outlined,
                        ),
                        title: Text(reference.name),
                        subtitle: MobileText(
                          reference.remote
                              ? 'Remote tracking branch'
                              : 'Local branch',
                        ),
                        selected: branch.matches(widget.selected),
                        onTap: () => Navigator.of(context).pop(branch),
                      );
                    },
                  ),
          ),
        ],
      ),
    );
  }
}
