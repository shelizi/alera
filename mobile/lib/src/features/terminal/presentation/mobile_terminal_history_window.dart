import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';

import '../domain/mobile_terminal_history_projection.dart';

typedef MobileHistoryPageLoader = Future<MobileTerminalHistoryPage> Function({
  required int before,
  required int limit,
});

/// Viewport-driven cache over one immutable recording. Rows have stable
/// absolute indexes; older pages never prepend to the viewport's item list.
/// The latest page is pinned so returning to the tail is immediate.
final class MobileTerminalHistoryWindow extends ChangeNotifier {
  MobileTerminalHistoryWindow({
    required this.initial,
    required MobileHistoryPageLoader loadPage,
    this.maxCachedPages = 5,
  }) : assert(maxCachedPages >= 2),
       _loadPage = loadPage;

  factory MobileTerminalHistoryWindow.fromProjection(
    MobileTerminalHistoryProjection projection,
  ) => MobileTerminalHistoryWindow(
    initial: projection.initialPage,
    loadPage: projection.previous,
  );

  final MobileTerminalHistoryPage initial;
  final MobileHistoryPageLoader _loadPage;
  final int maxCachedPages;
  final _pages = <int, MobileTerminalHistoryPage>{};
  final _pending = <int, Future<void>>{};
  final _failed = <int>{};
  bool _disposed = false;

  int get totalRows => initial.totalRows;
  int get cachedPages => 1 + _pages.length;
  int get inFlight => _pending.length;
  int get pageRows => math.max(
    1,
    math.min(
      MobileTerminalHistoryProjection.maxPageRows,
      MobileTerminalHistoryProjection.maxPageCells ~/ initial.cols,
    ),
  );

  int _pageEnd(int row) =>
      initial.start - ((initial.start - 1 - row) ~/ pageRows) * pageRows;

  MobileTerminalHistoryRow? rowAt(int index) {
    if (_disposed || index < 0 || index >= totalRows) return null;
    if (index >= initial.start) return initial.rows[index - initial.start];
    final end = _pageEnd(index);
    final page = _pages[end];
    return page == null ? null : page.rows[index - page.start];
  }

  bool failedAt(int index) =>
      index >= 0 && index < initial.start && _failed.contains(_pageEnd(index));

  /// Request only visible pages, plus one page when the viewport approaches
  /// the older edge. Rapid jumps never queue an unbounded number of requests.
  void ensureViewport(int first, int last, {int lookaheadRows = 80}) {
    if (_disposed || totalRows == 0 || first > last) return;
    final lower = first.clamp(0, totalRows - 1);
    final upper = last.clamp(0, totalRows - 1);
    final needed = <int>{};
    for (var row = lower; row <= upper && row < initial.start;) {
      final end = _pageEnd(row);
      needed.add(end);
      row = end;
    }
    // Touch visible pages in LRU order before requesting anything else.
    for (final end in needed) {
      final page = _pages.remove(end);
      if (page != null) _pages[end] = page;
    }
    for (final end in needed) {
      _request(end);
    }
    if (lookaheadRows > 0 && lower > 0) {
      final older = math.max(0, lower - lookaheadRows);
      if (older < initial.start) _request(_pageEnd(older));
    }
  }

  void retryAt(int index) {
    if (_disposed || index < 0 || index >= initial.start) return;
    final end = _pageEnd(index);
    _failed.remove(end);
    _request(end);
  }

  void _request(int end) {
    if (_disposed ||
        _pages.containsKey(end) ||
        _pending.containsKey(end) ||
        _failed.contains(end) ||
        _pending.length >= 2)
      return;
    // A microtask establishes the in-flight entry before even an immediate
    // fake or cache-backed loader can finish.
    final future = Future<void>.microtask(() async {
      try {
        if (_disposed) return;
        final page = await _loadPage(before: end, limit: pageRows);
        if (_disposed) return;
        final start = math.max(0, end - pageRows);
        if (page.start != start ||
            page.end != end ||
            page.totalRows != totalRows ||
            page.cols != initial.cols ||
            page.viewportRows != initial.viewportRows ||
            page.alternateScreen != initial.alternateScreen ||
            page.rows.length != end - start) {
          throw StateError('Terminal history page identity mismatch');
        }
        for (var i = 0; i < page.rows.length; i++) {
          if (page.rows[i].index != start + i) {
            throw StateError('Terminal history row index mismatch');
          }
        }
        _pages[end] = page;
        while (_pages.length >= maxCachedPages) {
          _pages.remove(_pages.keys.first);
        }
      } on Object {
        if (!_disposed) _failed.add(end);
      } finally {
        _pending.remove(end);
        if (!_disposed) notifyListeners();
      }
    });
    _pending[end] = future;
    unawaited(future);
  }

  @override
  void dispose() {
    _disposed = true;
    _pages.clear();
    _failed.clear();
    _pending.clear();
    super.dispose();
  }
}
