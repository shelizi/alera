import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';

import 'dart:async';
import 'dart:collection';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/layout/workspace_panel_scope.dart';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_content_groups.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_change_observer.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_search_history.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_replace_preview.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_replace_preview_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_search_history_sheet.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_search_result_browser.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart'
    show MobileRuntimeClient, MobileRuntimeConflictException;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:logging/logging.dart';

typedef MobileContentSearch =
    Future<MobileWorkspaceContentSearchResult> Function(
      String query,
      bool caseSensitive,
    );

/// The rendered row identity and its offset inside the viewport, not a
/// guessed pixel height for rows that may wrap at different text scales.
class _SearchScrollAnchor {
  const _SearchScrollAnchor(this.key, this.inset, this.generation, this.epoch);

  final String key;
  final double inset;
  final int generation;
  final int epoch;
}

class WorkspaceContentSearchScreen extends StatefulWidget {
  const WorkspaceContentSearchScreen({
    super.key,
    required this.search,
    required this.openHit,
    required this.quickOpen,
    this.workspaceId,
    this.cursorClient,
    this.changeSource,
    this.readForReplace,
    this.writeForReplace,
    this.historyRepository,
    this.resultViewer,
  }) : assert(cursorClient == null || workspaceId != null);

  final String? workspaceId;
  final MobileWorkspaceContentCursorClient? cursorClient;
  final MobileRuntimeClient? changeSource;
  final MobileReplaceSnapshotReader? readForReplace;
  final MobileReplaceFileWriter? writeForReplace;
  final MobileWorkspaceSearchHistoryRepository? historyRepository;
  final MobileContentSearch search;
  final Future<void> Function(MobileWorkspaceContentHit hit) openHit;
  final Future<void> Function() quickOpen;
  final WorkspaceSearchResultViewerBuilder? resultViewer;

  @override
  State<WorkspaceContentSearchScreen> createState() =>
      _WorkspaceContentSearchScreenState();
}

class _WorkspaceContentSearchScreenState
    extends State<WorkspaceContentSearchScreen> {
  static final _logger = Logger('MobileWorkspaceSearchHistory');
  final _query = TextEditingController();
  final _include = TextEditingController();
  final _exclude = TextEditingController();
  final _focus = FocusNode();
  final _scroll = ScrollController();
  final _resultSliverKey = GlobalKey();
  MobileWorkspaceContentCursorSession? _session;
  int _nextPage = 0;
  Future<void>? _closing;
  bool _stopped = false;
  bool _regex = false;
  bool _wholeWord = false;
  bool _showPaths = false;
  bool _tree = false;
  bool _collapsedByDefault = false;
  bool _nearEndScheduled = false;
  bool _userScrollingDown = false;
  int _scrollEpoch = 0;
  int _anchorRevision = 0;
  int? _selectedHit;
  final _collapseOverrides = <String>{};
  MobileContentGroups? _groups;
  List<MobileWorkspaceContentHit> _hits = [];
  late List<MobileWorkspaceContentHit> _hitView = UnmodifiableListView(_hits);
  MobileContentRowIndex? _rowIndex;

  bool _isCollapsed(String key) =>
      _collapsedByDefault != _collapseOverrides.contains(key);

  void _refreshRows() {
    _rowIndex = _groups?.indexedRows(tree: _tree, isCollapsed: _isCollapsed);
  }

  void _appendGroups(List<MobileWorkspaceContentHit> items) {
    if (items.isEmpty) return;
    // _hits and its view are replaced, never cleared, on a new generation.
    // An earlier frame can still safely resolve its original hit indexes.
    _hits.addAll(items);
    final groups = _groups;
    if (groups == null) {
      _groups = MobileContentGroups(items);
      _refreshRows();
    } else {
      groups.append(items);
    }
  }

  void _resetGroups() {
    _collapsedByDefault = false;
    _collapseOverrides.clear();
    _selectedHit = null;
    _anchorRevision++;
    _hits = [];
    _hitView = UnmodifiableListView(_hits);
    _groups = null;
    _refreshRows();
  }

  void _toggleGroup(String key) {
    final anchor = _captureAnchor(preferredKey: key);
    setState(() {
      if (!_collapseOverrides.add(key)) _collapseOverrides.remove(key);
      _rowIndex?.setCollapsed(key, _isCollapsed(key));
    });
    _restoreAnchor(anchor);
  }

  void _setAllCollapsed(bool collapsed) => setState(() {
    _collapsedByDefault = collapsed;
    _collapseOverrides.clear();
    _rowIndex?.refreshCollapseState();
  });

  bool get _paged => widget.cursorClient != null;
  MobileWorkspaceContentOptionsClient? get _advanced {
    final client = widget.cursorClient;
    return client is MobileWorkspaceContentOptionsClient &&
            client.supportsWorkspaceContentOptions
        ? client
        : null;
  }

  MobileWorkspaceContentSearchOptions get _options =>
      MobileWorkspaceContentSearchOptions(
        regex: _regex,
        wholeWord: _wholeWord,
        include: _include.text,
        exclude: _exclude.text,
      );

  bool get _routeCurrent =>
      (WorkspacePanelScope.maybeOf(context)?.isActive() ?? true) &&
      (ModalRoute.of(context)?.isCurrent ?? true);

  bool get _canPrefetch {
    if (!mounted ||
        _loading ||
        _opening ||
        _resultStale ||
        _error != null ||
        _session == null ||
        !_scroll.hasClients ||
        !_routeCurrent) {
      return false;
    }
    final position = _scroll.position;
    if (!position.hasContentDimensions) return false;
    // Prefetch about three quarters of a viewport ahead, with bounded
    // distance on both compact phones and tablets.
    final threshold = (position.viewportDimension * 0.75).clamp(240.0, 600.0);
    return position.extentAfter <= threshold;
  }

  bool _onScroll(ScrollNotification notification) {
    if (notification.depth != 0) return false;
    if (notification is UserScrollNotification) {
      _userScrollingDown = notification.direction == ScrollDirection.reverse;
      if (notification.direction != ScrollDirection.idle) _scrollEpoch++;
    }
    if (notification is ScrollUpdateNotification &&
        (notification.dragDetails != null || _userScrollingDown)) {
      _scrollEpoch++;
      if ((notification.scrollDelta ?? 0) > 0) _loadNearEnd();
    } else if (notification is OverscrollNotification &&
        notification.dragDetails != null &&
        notification.overscroll > 0) {
      _scrollEpoch++;
      _loadNearEnd();
    }
    if (notification is ScrollEndNotification) _userScrollingDown = false;
    return false;
  }

  void _loadNearEnd() {
    if (_nearEndScheduled || !_canPrefetch) return;
    final generation = _generation;
    final session = _session;
    _nearEndScheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _nearEndScheduled = false;
      // Recheck after layout: an explicit load, scroll away, error, route
      // change, or cancelled generation may have invalidated this demand.
      if (_current(generation) &&
          identical(session, _session) &&
          _canPrefetch) {
        unawaited(_more());
      }
    });
  }

  RenderSliverMultiBoxAdaptor? get _renderedResults {
    final render = _resultSliverKey.currentContext?.findRenderObject();
    return render is RenderSliverMultiBoxAdaptor && render.attached
        ? render
        : null;
  }

  double? _rowRevealOffset(RenderBox child) {
    if (!child.attached || !child.hasSize) return null;
    return RenderAbstractViewport.maybeOf(child)
        ?.getOffsetToReveal(child, 0)
        .offset;
  }

  _SearchScrollAnchor? _captureAnchor({String? preferredKey}) {
    final rows = _rowIndex;
    final render = _renderedResults;
    if (rows == null || render == null || !_scroll.hasClients) return null;
    final position = _scroll.position;
    // Never counteract an active user drag or fling with an anchor jump.
    if (!position.hasContentDimensions || position.isScrollingNotifier.value) {
      return null;
    }
    for (
      var child = render.firstChild;
      child != null;
      child = render.childAfter(child)
    ) {
      final index = render.indexOf(child);
      if (index < 0 || index >= rows.length) continue;
      final offset = _rowRevealOffset(child);
      if (offset == null ||
          offset + child.size.height <= position.pixels ||
          offset >= position.pixels + position.viewportDimension) {
        continue;
      }
      final key = rows.rowAt(index).key;
      if (preferredKey != null && preferredKey != key) continue;
      return _SearchScrollAnchor(
        key,
        offset - position.pixels,
        _generation,
        _scrollEpoch,
      );
    }
    return null;
  }

  void _restoreAnchor(_SearchScrollAnchor? anchor) {
    if (anchor == null) return;
    final revision = ++_anchorRevision;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!_current(anchor.generation) ||
          revision != _anchorRevision ||
          anchor.epoch != _scrollEpoch ||
          !_scroll.hasClients ||
          !_routeCurrent) {
        return;
      }
      final position = _scroll.position;
      if (!position.hasContentDimensions ||
          position.isScrollingNotifier.value) {
        return;
      }
      final index = _rowIndex?.indexOf(anchor.key);
      final render = _renderedResults;
      if (index == null || render == null) return;
      // SliverList retains keyed children when possible. Correct the
      // actual measured offset only if the same row remains laid out.
      for (
        var child = render.firstChild;
        child != null;
        child = render.childAfter(child)
      ) {
        if (render.indexOf(child) != index) continue;
        final offset = _rowRevealOffset(child);
        if (offset == null) return;
        final target = (offset - anchor.inset).clamp(
          position.minScrollExtent,
          position.maxScrollExtent,
        );
        if ((target - position.pixels).abs() > 0.5) {
          _scroll.jumpTo(target);
        }
        return;
      }
    });
  }

  bool _caseSensitive = false;
  bool _loading = false;
  bool _opening = false;
  int _generation = 0;
  MobileWorkspaceContentSearchResult? _result;
  String? _error;
  MobileWorkspaceSearchRecipe? _submittedRecipe;
  bool _resultStale = false;
  bool _pendingLiveRefresh = false;
  bool _liveRefreshScheduled = false;
  late final _changeObserver = MobileWorkspaceChangeObserver(
    onChanged: _onHostFilesChanged,
  );

  void _onHostFilesChanged() {
    if (!mounted || _submittedRecipe == null) return;
    setState(() {
      _resultStale = true;
      // An explicit Stop is not a request to restart in the background.
      _pendingLiveRefresh = !_stopped;
    });
  }

  bool get _canLiveRefresh =>
      _pendingLiveRefresh &&
      !_loading &&
      !_opening &&
      !_stopped &&
      _routeCurrent &&
      _validQuery &&
      _submittedRecipe?.sameAs(_currentRecipe) == true;

  void _scheduleLiveRefresh() {
    if (_liveRefreshScheduled || !_canLiveRefresh) return;
    _liveRefreshScheduled = true;
    final generation = _generation;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _liveRefreshScheduled = false;
      if (_current(generation) && _canLiveRefresh) {
        unawaited(_run(recordHistory: false, retain: true));
      }
    });
  }

  @override
  void didUpdateWidget(covariant WorkspaceContentSearchScreen oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.workspaceId != widget.workspaceId ||
        !identical(oldWidget.cursorClient, widget.cursorClient) ||
        !identical(oldWidget.changeSource, widget.changeSource)) {
      // Retire an old workspace's cursor on its original connection.
      final session = _session;
      _session = null;
      if (session != null) {
        _closing = _close(session, client: oldWidget.cursorClient);
      }
      _invalidate();
    }
  }

  @override
  void dispose() {
    _changeObserver.dispose();
    _generation++;
    final session = _session;
    _session = null;
    if (session != null) unawaited(_close(session));
    _query.dispose();
    _include.dispose();
    _exclude.dispose();
    _focus.dispose();
    _scroll.dispose();
    super.dispose();
  }

  Future<void> _close(
    MobileWorkspaceContentCursorSession session, {
    MobileWorkspaceContentCursorClient? client,
  }) async {
    try {
      await (client ?? widget.cursorClient)!.cancelWorkspaceContentCursor(
        session,
      );
    } on Object {
      // Disconnect and idle expiry also release Host cursors. Do not apply
      // an obsolete response or claim a failed cancellation was acknowledged.
    }
  }

  void _stop({required bool clear}) {
    _generation++;
    final session = _session;
    _session = null;
    if (session != null) {
      _closing = _close(session);
    }
    setState(() {
      _stopped = !clear;
      _loading = false;
      _pendingLiveRefresh = false;
      if (clear) {
        _submittedRecipe = null;
        _resultStale = false;
        _result = null;
        _resetGroups();
      }
      _error = null;
    });
  }

  void _invalidate() => _stop(clear: true);

  bool get _validQuery =>
      _query.text.isNotEmpty &&
      _query.text.length <= 256 &&
      !_query.text.contains('\n') &&
      !_query.text.contains('\r') &&
      !_query.text.contains('\u0000') &&
      _options.validPaths;

  bool _current(int generation) => mounted && generation == _generation;

  Future<void> _loadPages(int generation) async {
    final client = widget.cursorClient!;
    final session = _session!;
    // Empty pages are progress, not completion. Pull until a nonempty page
    // or done; every RPC releases the Host's bulk slot between slices.
    while (_current(generation) && identical(_session, session)) {
      final page = await client.nextWorkspaceContentCursor(session, _nextPage);
      if (!_current(generation) || !identical(_session, session)) return;
      final result = page.result;
      _validatePage(page, _hits.length, _result);
      final anchor = result.items.isNotEmpty ? _captureAnchor() : null;
      setState(() {
        _appendGroups(result.items);
        _result = MobileWorkspaceContentSearchResult(
          items: _hitView,
          scannedFiles: result.scannedFiles,
          skippedFiles: result.skippedFiles,
          limited: result.limited,
          readBytes: result.readBytes,
          indexSkippedFiles: result.indexSkippedFiles,
          omittedMatches: result.omittedMatches,
          pathFilteredFiles: result.pathFilteredFiles,
        );
        _nextPage++;
      });
      _restoreAnchor(anchor);
      if (page.done) {
        _session = null;
        await _close(session);
        return;
      }
      if (result.items.isNotEmpty) return;
    }
  }

  void _validatePage(
    MobileWorkspaceContentCursorPage page,
    int loaded,
    MobileWorkspaceContentSearchResult? previous,
  ) {
    final result = page.result;
    if (page.totalMatches != loaded + result.items.length ||
        result.scannedFiles < (previous?.scannedFiles ?? 0) ||
        result.skippedFiles < (previous?.skippedFiles ?? 0) ||
        result.omittedMatches < (previous?.omittedMatches ?? 0) ||
        result.pathFilteredFiles < (previous?.pathFilteredFiles ?? 0) ||
        (previous?.readBytes != null &&
            (result.readBytes == null ||
                result.readBytes! < previous!.readBytes! ||
                result.indexSkippedFiles! < previous.indexSkippedFiles!))) {
      throw const FormatException('Workspace search page is inconsistent');
    }
  }

  /// A new cursor has its own page/count invariants. Keep the old projection
  /// until the new cursor has at least the previous loaded count or is done.
  /// Do not eagerly drain the entire search if the user loaded only one page.
  Future<void> _loadRetainedPages(int generation, int desired) async {
    final client = widget.cursorClient!;
    final session = _session!;
    final fresh = <MobileWorkspaceContentHit>[];
    MobileWorkspaceContentSearchResult? previous;
    while (_current(generation) && identical(_session, session)) {
      final page = await client.nextWorkspaceContentCursor(session, _nextPage);
      if (!_current(generation) || !identical(_session, session)) return;
      _validatePage(page, fresh.length, previous);
      final result = page.result;
      fresh.addAll(result.items);
      previous = result;
      _nextPage++;
      if (page.done || fresh.length >= desired) {
        if (page.done) _session = null;
        _publishRetainedResult(
          MobileWorkspaceContentSearchResult(
            items: fresh,
            scannedFiles: result.scannedFiles,
            skippedFiles: result.skippedFiles,
            limited: result.limited,
            readBytes: result.readBytes,
            indexSkippedFiles: result.indexSkippedFiles,
            omittedMatches: result.omittedMatches,
            pathFilteredFiles: result.pathFilteredFiles,
          ),
        );
        if (page.done) await _close(session, client: client);
        return;
      }
    }
  }

  void _publishRetainedResult(MobileWorkspaceContentSearchResult result) {
    final anchor = _captureAnchor();
    final selectedIndex = _selectedHit;
    final selected = selectedIndex != null && selectedIndex < _hits.length
        ? _hits[selectedIndex]
        : null;
    setState(() {
      // Replace, never clear the previous backing array. The old keyed frame
      // and any open viewer may still hold its read-only view.
      _hits = [];
      _hitView = UnmodifiableListView(_hits);
      _groups = null;
      _appendGroups(result.items);
      _refreshRows();
      final index = selected == null
          ? -1
          : _hits.indexWhere(
              (hit) =>
                  hit.relativePath == selected.relativePath &&
                  hit.line == selected.line &&
                  hit.column == selected.column &&
                  hit.matched == selected.matched,
            );
      _selectedHit = index < 0 ? null : index;
      _result = MobileWorkspaceContentSearchResult(
        items: _hitView,
        scannedFiles: result.scannedFiles,
        skippedFiles: result.skippedFiles,
        limited: result.limited,
        readBytes: result.readBytes,
        indexSkippedFiles: result.indexSkippedFiles,
        omittedMatches: result.omittedMatches,
        pathFilteredFiles: result.pathFilteredFiles,
      );
      _resultStale = _pendingLiveRefresh;
    });
    _restoreAnchor(anchor);
  }

  MobileWorkspaceSearchRecipe get _currentRecipe => MobileWorkspaceSearchRecipe(
    query: _query.text,
    caseSensitive: _caseSensitive,
    options: _advanced == null
        ? const MobileWorkspaceContentSearchOptions()
        : _options,
  );

  Future<void> _recordHistory(MobileWorkspaceSearchRecipe recipe) async {
    final repository = widget.historyRepository;
    if (repository == null) return;
    try {
      await repository.update((history) => history.record(recipe));
    } on Object catch (error) {
      // Search text and local-storage payloads must never reach logs.
      _logger.warning('Search history write failed: ${error.runtimeType}');
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: MobileText('Could not save local search history.'),
          ),
        );
      }
    }
  }

  Future<void> _showHistory() async {
    final repository = widget.historyRepository;
    if (repository == null || _opening || _loading) return;
    final generation = _generation;
    _focus.unfocus();
    setState(() => _opening = true);
    try {
      final history = await repository.load();
      if (!mounted || !_current(generation) || !_routeCurrent) return;
      final recipe = await showWorkspaceSearchHistorySheet(
        context,
        repository: repository,
        initial: history,
        current: _currentRecipe,
        supportsAdvanced: _advanced != null,
      );
      if (!_current(generation) ||
          recipe == null ||
          !recipe.valid ||
          (_advanced == null && !recipe.options.isDefault)) {
        return;
      }
      _query.text = recipe.query;
      _caseSensitive = recipe.caseSensitive;
      _regex = recipe.options.regex;
      _wholeWord = recipe.options.wholeWord;
      _include.text = recipe.options.include;
      _exclude.text = recipe.options.exclude;
      _showPaths = _include.text.isNotEmpty || _exclude.text.isNotEmpty;
      // Restoring a saved query never executes a Host search implicitly.
      _invalidate();
    } on Object catch (error) {
      _logger.warning('Search history read failed: ${error.runtimeType}');
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: MobileText('Could not open local search history.'),
          ),
        );
      }
    } finally {
      if (mounted) setState(() => _opening = false);
    }
  }

  Future<void> _run({bool recordHistory = true, bool retain = false}) async {
    if (_loading || !_validQuery) return;
    retain = retain && _submittedRecipe?.sameAs(_currentRecipe) == true;
    if (!retain) _focus.unfocus();
    final generation = ++_generation;
    final cursorClient = widget.cursorClient;
    final desired = _hits.isEmpty ? 1 : _hits.length;
    _submittedRecipe = _currentRecipe;
    final query = _query.text;
    final caseSensitive = _caseSensitive;
    final options = _options;
    final advanced = _advanced;
    if (recordHistory) unawaited(_recordHistory(_currentRecipe));
    final previous = _session;
    _session = null;
    setState(() {
      _loading = true;
      _stopped = false;
      _pendingLiveRefresh = false;
      _resultStale = retain;
      if (!retain) {
        _result = null;
        _resetGroups();
      }
      _error = null;
    });
    try {
      await _closing;
      if (previous != null) await _close(previous);
      if (!_current(generation)) return;
      if (_paged) {
        final session = advanced != null && !options.isDefault
            ? await advanced.startWorkspaceContentWithOptions(
                workspaceId: widget.workspaceId!,
                query: query,
                caseSensitive: caseSensitive,
                options: options,
              )
            : await cursorClient!.startWorkspaceContentCursor(
                workspaceId: widget.workspaceId!,
                query: query,
                caseSensitive: caseSensitive,
              );
        if (!_current(generation)) {
          await _close(session, client: cursorClient);
          return;
        }
        _session = session;
        _nextPage = 0;
        if (retain) {
          await _loadRetainedPages(generation, desired);
        } else {
          await _loadPages(generation);
        }
      } else {
        final result = await widget.search(query, caseSensitive);
        if (_current(generation)) {
          if (retain) {
            _publishRetainedResult(result);
          } else {
            setState(() {
              _result = result;
              _appendGroups(result.items);
            });
          }
        }
      }
    } on Object catch (error) {
      if (_current(generation)) {
        // A failed retained refresh cannot use the new cursor with old rows.
        if (retain) {
          final session = _session;
          _session = null;
          if (session != null) _closing = _close(session, client: cursorClient);
        }
        setState(
          () => _error =
              error is MobileRuntimeConflictException &&
                  error.code == 'workspace_content_pattern_invalid'
              ? mobileText(
                  context,
                  'Invalid regular expression or search pattern.',
                )
              : mobileText(
                  context,
                  'Search failed. Retry when the host is available.',
                ),
        );
      }
    } finally {
      if (_current(generation)) setState(() => _loading = false);
    }
  }

  Future<void> _more() async {
    if (_loading || _resultStale || _session == null) return;
    final generation = _generation;
    setState(() {
      _loading = true;
      _error = null;
    });
    try {
      await _loadPages(generation);
    } on Object {
      if (_current(generation)) {
        setState(
          () => _error = mobileText(
            context,
            'Page unavailable. Retry or restart the search.',
          ),
        );
      }
    } finally {
      if (_current(generation)) setState(() => _loading = false);
    }
  }

  Future<void> _replacePreview() async {
    final result = _result;
    final read = widget.readForReplace;
    if (_loading ||
        _opening ||
        _resultStale ||
        result == null ||
        result.items.isEmpty ||
        read == null) {
      return;
    }
    final hits = List<MobileWorkspaceContentHit>.unmodifiable(result.items);
    final partial =
        _session != null ||
        _stopped ||
        result.limited ||
        result.skippedFiles > 0 ||
        _error != null;
    _focus.unfocus();
    var writeAttempted = false;
    await _open(
      () => Navigator.of(context).push<void>(
        MaterialPageRoute<void>(
          builder: (_) => WorkspaceReplacePreviewScreen(
            hits: hits,
            read: read,
            partialSearch: partial,
            regexSearch: _regex,
            write: widget.writeForReplace,
            onWriteAttempted: () => writeAttempted = true,
          ),
        ),
      ),
    );
    if (mounted && writeAttempted) {
      _invalidate();
      await _run(recordHistory: false);
    }
  }

  Future<void> _openMatch(int index) async {
    if (_opening || _resultStale || index < 0 || index >= _hits.length) return;
    final hit = _hits[index];
    setState(() => _selectedHit = index);
    _focus.unfocus();
    final viewer = widget.resultViewer;
    if (viewer == null) {
      await _open(() => widget.openHit(hit));
      return;
    }
    final generation = _generation;
    final hits = _hitView;
    await _open(
      () => Navigator.of(context).push<void>(
        MaterialPageRoute<void>(
          builder: (_) => WorkspaceSearchResultBrowser(
            hits: hits,
            initialIndex: index,
            canLoadMore: () =>
                _current(generation) && !_resultStale && _session != null,
            loadMore: () async {
              if (!_current(generation) || _resultStale) {
                throw StateError('Search changed');
              }
              if (_loading) throw StateError('Search page already loading');
              await _more();
              if (!_current(generation) || _error != null) {
                throw StateError('Search page unavailable');
              }
            },
            onSelected: (selected) {
              if (_current(generation)) setState(() => _selectedHit = selected);
            },
            viewer: viewer,
          ),
        ),
      ),
    );
  }

  Future<void> _nextMatch() async {
    if (_opening || _loading || _resultStale) return;
    final selected = _selectedHit;
    final target = (selected ?? -1) + 1;
    final generation = _generation;
    if (target >= _hits.length && _session != null) {
      await _more();
    }
    if (!_current(generation) || _selectedHit != selected || _opening) return;
    if (target < _hits.length) await _openMatch(target);
  }

  Future<void> _open(Future<void> Function() action) async {
    if (_opening) return;
    final anchor = _captureAnchor();
    setState(() => _opening = true);
    try {
      await action();
    } on Object {
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: MobileText('Could not open the selected file.'),
          ),
        );
      }
    } finally {
      if (mounted) {
        setState(() => _opening = false);
        _restoreAnchor(anchor);
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    _changeObserver.bind(
      widget.changeSource,
      widget.workspaceId ?? '',
      active: WorkspacePanelScope.watchIsCurrent(context),
    );
    _scheduleLiveRefresh();
    final result = _result;
    final rows = _rowIndex;
    final colors = Theme.of(context).colorScheme;
    const chipLabelPadding = EdgeInsets.symmetric(
      horizontal: AleraTokens.space4,
    );
    final embedded = WorkspacePanelScope.maybeOf(context) != null;
    return Scaffold(
      appBar: AppBar(
        automaticallyImplyLeading: !embedded,
        centerTitle: embedded ? false : null,
        toolbarHeight: embedded ? AleraTokens.minTapTarget : null,
        titleSpacing: embedded ? AleraTokens.space12 : null,
        titleTextStyle: embedded
            ? Theme.of(context).textTheme.titleSmall
            : null,
        title: const MobileText('Search in workspace'),
        actions: [
          if (widget.historyRepository != null)
            IconButton(
              tooltip: mobileText(context, 'Search history'),
              icon: const Icon(Icons.history),
              onPressed: _loading || _opening ? null : _showHistory,
            ),
          if (widget.readForReplace != null &&
              result != null &&
              result.items.isNotEmpty)
            IconButton(
              tooltip: mobileText(context, 'Preview replacements'),
              icon: const Icon(Icons.find_replace),
              onPressed: _opening || _loading || _resultStale
                  ? null
                  : _replacePreview,
            ),
          IconButton(
            tooltip: mobileText(context, 'Quick Open File'),
            icon: const Icon(Icons.insert_drive_file_outlined),
            onPressed: _opening ? null : () => _open(widget.quickOpen),
          ),
          const WorkspacePanelActions(),
        ],
      ),
      bottomNavigationBar: result != null && result.items.isNotEmpty
          ? SafeArea(
              top: false,
              child: Material(
                color: colors.surfaceContainerLow,
                child: Row(
                  children: [
                    IconButton(
                      tooltip: mobileText(context, 'Previous match'),
                      icon: const Icon(Icons.keyboard_arrow_up),
                      onPressed:
                          !_opening &&
                              !_loading &&
                              !_resultStale &&
                              (_selectedHit ?? 0) > 0
                          ? () => _openMatch(_selectedHit! - 1)
                          : null,
                    ),
                    Expanded(
                      child: Text(
                        mobileText(context, 'Match {index} / {total} loaded', {
                          'index': _selectedHit == null ? 0 : _selectedHit! + 1,
                          'total': result.items.length,
                        }),
                        key: const ValueKey('workspace-content-match-position'),
                        textAlign: TextAlign.center,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                    IconButton(
                      tooltip: mobileText(context, 'Next match'),
                      icon: const Icon(Icons.keyboard_arrow_down),
                      onPressed:
                          !_opening &&
                              !_loading &&
                              !_resultStale &&
                              ((_selectedHit ?? -1) + 1 < result.items.length ||
                                  _session != null)
                          ? _nextMatch
                          : null,
                    ),
                  ],
                ),
              ),
            )
          : null,
      body: SafeArea(
        child: NotificationListener<ScrollNotification>(
          onNotification: _onScroll,
          child: CustomScrollView(
            controller: _scroll,
            keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
            slivers: [
              SliverToBoxAdapter(
                child: Padding(
                  padding: const EdgeInsets.fromLTRB(
                    AleraTokens.space12,
                    AleraTokens.space8,
                    AleraTokens.space4,
                    AleraTokens.space4,
                  ),
                  child: Row(
                    children: [
                      Expanded(
                        child: TextField(
                          controller: _query,
                          focusNode: _focus,
                          autofocus: true,
                          maxLines: 1,
                          textInputAction: TextInputAction.search,
                          onChanged: (_) => _invalidate(),
                          inputFormatters: [
                            LengthLimitingTextInputFormatter(256),
                          ],
                          decoration: InputDecoration(
                            hintText: mobileText(
                              context,
                              'Find text across files',
                            ),
                            prefixIcon: const Icon(Icons.search),
                            suffixIcon: _query.text.isEmpty
                                ? null
                                : IconButton(
                                    tooltip: mobileText(
                                      context,
                                      'Clear text search',
                                    ),
                                    icon: const Icon(Icons.close),
                                    onPressed: () {
                                      _query.clear();
                                      _invalidate();
                                    },
                                  ),
                          ),
                          onSubmitted: (_) => _run(),
                        ),
                      ),
                      IconButton(
                        tooltip: mobileText(context, 'Match case'),
                        isSelected: _caseSensitive,
                        icon: const Icon(Icons.text_fields),
                        onPressed: () {
                          _caseSensitive = !_caseSensitive;
                          _invalidate();
                        },
                      ),
                      if (_paged && (_session != null || _loading) && !_stopped)
                        IconButton(
                          tooltip: mobileText(
                            context,
                            'Cancel workspace search',
                          ),
                          icon: const Icon(Icons.stop_circle_outlined),
                          onPressed: () => _stop(clear: false),
                        ),
                      IconButton(
                        tooltip: mobileText(context, 'Search workspace'),
                        icon: const Icon(Icons.arrow_forward),
                        onPressed: _loading || !_validQuery ? null : _run,
                      ),
                    ],
                  ),
                ),
              ),
              if (_advanced != null)
                SliverToBoxAdapter(
                  child: Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 12),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        SingleChildScrollView(
                          scrollDirection: Axis.horizontal,
                          child: Row(
                            spacing: AleraTokens.space8,
                            children: [
                              FilterChip(
                                labelPadding: chipLabelPadding,
                                label: const MobileText('Regex (.*)'),
                                selected: _regex,
                                onSelected: (value) {
                                  _regex = value;
                                  _invalidate();
                                },
                              ),
                              FilterChip(
                                labelPadding: chipLabelPadding,
                                label: const MobileText('Whole word'),
                                selected: _wholeWord,
                                onSelected: (value) {
                                  _wholeWord = value;
                                  _invalidate();
                                },
                              ),
                              FilterChip(
                                labelPadding: chipLabelPadding,
                                label: MobileText(
                                  _include.text.isNotEmpty ||
                                          _exclude.text.isNotEmpty
                                      ? 'Path filters (active)'
                                      : 'Path filters',
                                ),
                                selected: _showPaths,
                                onSelected: (value) =>
                                    setState(() => _showPaths = value),
                              ),
                            ],
                          ),
                        ),
                        if (_showPaths) ...[
                          TextField(
                            key: const ValueKey('workspace-search-include'),
                            controller: _include,
                            maxLines: 1,
                            inputFormatters: [
                              LengthLimitingTextInputFormatter(1024),
                            ],
                            decoration: InputDecoration(
                              labelText: mobileText(
                                context,
                                'Files to include',
                              ),
                              hintText: '*.rs, src/**',
                            ),
                            onChanged: (_) => _invalidate(),
                          ),
                          TextField(
                            key: const ValueKey('workspace-search-exclude'),
                            controller: _exclude,
                            maxLines: 1,
                            inputFormatters: [
                              LengthLimitingTextInputFormatter(1024),
                            ],
                            decoration: InputDecoration(
                              labelText: mobileText(
                                context,
                                'Files to exclude',
                              ),
                              hintText: '**/generated/**, *.lock',
                            ),
                            onChanged: (_) => _invalidate(),
                          ),
                          const Padding(
                            padding: EdgeInsets.symmetric(vertical: 8),
                            child: MobileText(
                              'Comma-separated workspace-relative glob patterns. Existing ignore rules still apply.',
                            ),
                          ),
                        ],
                        if (!_options.validPaths)
                          const MobileText(
                            'Invalid path filter length or characters.',
                          ),
                        if (_regex)
                          const Padding(
                            padding: EdgeInsets.symmetric(vertical: 4),
                            child: MobileText(
                              'Rust regex syntax · single-line matches · no look-around or backreferences',
                            ),
                          ),
                      ],
                    ),
                  ),
                ),
              SliverToBoxAdapter(
                child: SizedBox(
                  height: 4,
                  child: _loading ? const LinearProgressIndicator() : null,
                ),
              ),
              SliverToBoxAdapter(
                child: Padding(
                  padding: const EdgeInsets.symmetric(
                    horizontal: AleraTokens.space12,
                    vertical: AleraTokens.space4,
                  ),
                  child: Text(
                    _resultStale && !_stopped && _error == null
                        ? mobileText(
                            context,
                            'Files changed · {count} previous matches · updating…',
                            {'count': result?.items.length ?? 0},
                          )
                        : _stopped
                        ? mobileText(
                            context,
                            'Search stopped on device · {count} partial matches',
                            {'count': result?.items.length ?? 0},
                          )
                        : _error ??
                              (result == null
                                  ? (_loading
                                        ? mobileText(
                                            context,
                                            'Searching on host…',
                                          )
                                        : mobileText(
                                            context,
                                            '{mode} search in UTF-8 files up to 512 KiB. Ignored files and build directories are excluded.',
                                            {
                                              'mode': mobileText(
                                                context,
                                                _regex ? 'Regex' : 'Literal',
                                              ),
                                            },
                                          ))
                                  : mobileText(
                                          context,
                                          '{count} matches · {scanned} text files searched · {skipped} skipped',
                                          {
                                            'count':
                                                '${result.items.length}${result.limited ? '+' : ''}',
                                            'scanned': result.scannedFiles,
                                            'skipped': result.skippedFiles,
                                          },
                                        ) +
                                        (_loading
                                            ? ' · ${mobileText(context, "Searching…")}'
                                            : _session != null
                                            ? ' · ${mobileText(context, "More files to search")}'
                                            : '') +
                                        (result.limited
                                            ? '. ${mobileText(context, "Search limit reached; refine your query.")}'
                                            : '')),
                    key: const ValueKey('workspace-content-search-status'),
                    style: Theme.of(context).textTheme.bodySmall?.copyWith(
                      color: _error == null
                          ? AleraTokens.foregroundMuted
                          : colors.error,
                    ),
                  ),
                ),
              ),
              if (result?.readBytes != null)
                SliverToBoxAdapter(
                  child: Padding(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 12,
                      vertical: 4,
                    ),
                    child: Text(
                      mobileText(
                        context,
                        'Index avoided reading {count} files · {size} KiB read',
                        {
                          'count': result!.indexSkippedFiles,
                          'size': (result.readBytes! / 1024).toStringAsFixed(1),
                        },
                      ),
                      key: const ValueKey('workspace-content-index-stats'),
                      style: Theme.of(context).textTheme.bodySmall,
                    ),
                  ),
                ),
              if (result != null &&
                  (result.pathFilteredFiles > 0 || result.omittedMatches > 0))
                SliverToBoxAdapter(
                  child: Padding(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 12,
                      vertical: 4,
                    ),
                    child: Text(
                      mobileText(context, '{count} files filtered by path', {
                            'count': result.pathFilteredFiles,
                          }) +
                          (result.omittedMatches > 0
                              ? ' · ${mobileText(context, '{count} matches omitted (empty or over 512 UTF-16 units)', {'count': result.omittedMatches})}'
                              : ''),
                      key: const ValueKey('workspace-content-filter-stats'),
                    ),
                  ),
                ),
              if (result != null && result.items.isNotEmpty)
                SliverToBoxAdapter(
                  child: Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 12),
                    child: Row(
                      children: [
                        Expanded(
                          child: Text(
                            mobileText(context, '{count} files', {
                              'count': _groups!.fileCount,
                            }),
                            key: const ValueKey('workspace-content-file-count'),
                            style: Theme.of(context).textTheme.bodyMedium,
                          ),
                        ),
                        IconButton(
                          tooltip: mobileText(
                            context,
                            _tree ? 'Show list' : 'Show tree',
                          ),
                          isSelected: _tree,
                          icon: Icon(
                            _tree
                                ? Icons.account_tree_outlined
                                : Icons.view_list_outlined,
                          ),
                          onPressed: () => setState(() {
                            _tree = !_tree;
                            _refreshRows();
                          }),
                        ),
                        IconButton(
                          tooltip: mobileText(context, 'Collapse all results'),
                          icon: const Icon(Icons.unfold_less),
                          onPressed: () => _setAllCollapsed(true),
                        ),
                        IconButton(
                          tooltip: mobileText(context, 'Expand all results'),
                          icon: const Icon(Icons.unfold_more),
                          onPressed: () => _setAllCollapsed(false),
                        ),
                      ],
                    ),
                  ),
                ),
              if (result != null)
                SliverList.builder(
                  key: _resultSliverKey,
                  itemCount: rows?.length ?? 0,
                  findChildIndexCallback: (key) =>
                      key is ValueKey<String> ? rows?.indexOf(key.value) : null,
                  itemBuilder: (context, i) {
                    final row = rows!.rowAt(i);
                    // Keep deep paths readable on phones. Full path identity
                    // remains unchanged, even when the indent is capped.
                    final indent = (row.depth.clamp(0, 6) * 12).toDouble();
                    if (row.kind != MobileContentRowKind.match) {
                      return Semantics(
                        key: ValueKey(row.key),
                        button: true,
                        expanded: !row.collapsed,
                        child: InkWell(
                          onTap: () => _toggleGroup(row.key),
                          child: Container(
                            color: colors.surfaceContainerLow,
                            constraints: const BoxConstraints(minHeight: 40),
                            padding: EdgeInsetsDirectional.fromSTEB(
                              8 + indent,
                              4,
                              12,
                              4,
                            ),
                            child: Row(
                              children: [
                                Icon(
                                  row.collapsed
                                      ? Icons.chevron_right
                                      : Icons.expand_more,
                                  size: 18,
                                ),
                                const SizedBox(width: 4),
                                Icon(
                                  row.kind == MobileContentRowKind.directory
                                      ? Icons.folder_outlined
                                      : Icons.insert_drive_file_outlined,
                                  size: 18,
                                ),
                                const SizedBox(width: 6),
                                Expanded(
                                  child: Tooltip(
                                    message: row.path,
                                    child: Text(
                                      row.label,
                                      maxLines: 1,
                                      overflow: TextOverflow.ellipsis,
                                      style: const TextStyle(
                                        fontWeight: FontWeight.w600,
                                      ),
                                    ),
                                  ),
                                ),
                                const SizedBox(width: 8),
                                Text(
                                  '${row.matchCount}',
                                  style: Theme.of(context).textTheme.bodySmall,
                                ),
                              ],
                            ),
                          ),
                        ),
                      );
                    }
                    final hit = result.items[row.hitIndex!];
                    return ListTile(
                      key: ValueKey(row.key),
                      selected: row.hitIndex == _selectedHit,
                      enabled: !_opening && !_resultStale,
                      dense: true,
                      contentPadding: EdgeInsetsDirectional.fromSTEB(
                        16 + indent,
                        0,
                        12,
                        0,
                      ),
                      minVerticalPadding: 4,
                      title: Text(
                        mobileText(context, 'Line {line} · Column {column}', {
                          'line': hit.line,
                          'column': hit.column,
                        }),
                        style: Theme.of(context).textTheme.bodySmall,
                      ),
                      subtitle: Text.rich(
                        TextSpan(
                          children: [
                            TextSpan(text: hit.before),
                            TextSpan(
                              text: hit.matched,
                              style: TextStyle(
                                backgroundColor: colors.primaryContainer,
                                color: colors.onPrimaryContainer,
                                fontWeight: FontWeight.bold,
                              ),
                            ),
                            TextSpan(text: hit.after),
                          ],
                        ),
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                      ),
                      onTap: _resultStale
                          ? null
                          : () => _openMatch(row.hitIndex!),
                    );
                  },
                ),
              if (_session != null && !_loading && !_resultStale)
                SliverToBoxAdapter(
                  child: Padding(
                    padding: const EdgeInsets.all(12),
                    child: OutlinedButton(
                      onPressed: _more,
                      child: MobileText(
                        _error == null ? 'Load more results' : 'Retry page',
                      ),
                    ),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}
