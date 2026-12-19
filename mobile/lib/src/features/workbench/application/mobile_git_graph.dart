import 'dart:collection';
import 'dart:math' as math;
import 'dart:typed_data';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:flutter/foundation.dart' show visibleForTesting;

/// Coordinates use lane indexes and fractional row heights. The complete
/// parent topology is computed before painting any row or clipping lanes.
class const MobileGitGraphSegment({
  required final int fromLane,
  required final int toLane,
  required final double fromY,
  required final double toY,
  required final int colorIndex,
});

typedef MobileGitGraphEdgeVisitor = void Function(
  int fromLane,
  int toLane,
  double fromY,
  double toY,
  int colorIndex,
);

class const MobileGitGraphRow({
  required final String commitId,
  required final int lane,
  required final int colorIndex,
  required final bool merge,
  required final List<MobileGitGraphSegment> segments,
}) {
  /// Skip off-screen straight lanes without instantiating their segments.
  /// Crossing edges must remain visible even if neither endpoint is visible.
  Iterable<MobileGitGraphSegment> visibleSegments(int firstLane, int count) {
    final end = firstLane + count;
    final source = segments;
    if (source is _CompactSegments) {
      return source.visible(firstLane, end);
    }
    return source.where(
      (edge) =>
          math.max(edge.fromLane, edge.toLane) >= firstLane &&
          math.min(edge.fromLane, edge.toLane) < end,
    );
  }

  /// Paint directly from compact lane/color pairs. Unlike visibleSegments,
  /// this does not allocate a segment object for each straight continuation.
  /// Keep crossing edges and their original drawing order.
  void visitVisibleSegments(
    int firstLane,
    int count,
    MobileGitGraphEdgeVisitor visit,
  ) {
    if (count <= 0) return;
    final end = firstLane + count;
    final source = segments;
    if (source is _CompactSegments) {
      source.visitVisible(firstLane, end, visit);
      return;
    }
    for (final edge in source) {
      if (math.max(edge.fromLane, edge.toLane) >= firstLane &&
          math.min(edge.fromLane, edge.toLane) < end) {
        visit(
          edge.fromLane,
          edge.toLane,
          edge.fromY,
          edge.toY,
          edge.colorIndex,
        );
      }
    }
  }
}

class const MobileGitGraphLayout({
  required final List<MobileGitGraphRow> rows,
  required final int laneCount,
  required final int continuingLanes,
  final bool valid = true,
  final bool tooWide = false,
}) {
  /// Physical lane/color slots, not logical continuation edges painted.
  @visibleForTesting
  int get allocatedContinuationSlots {
    final counted = HashSet<Uint32List>.identity();
    return rows.fold<int>(
      0,
      (count, row) => count + _newContinuationSlots(row.segments, counted),
    );
  }
}

class const _Lane({required final int colorIndex});

/// Full-height continuation edges are compact lane/color pairs, not one Dart
/// object per edge. Row-specific incoming and parent edges stay explicit.
/// The List interface preserves existing consumers and topology tests.
class _CompactSegments extends ListBase<MobileGitGraphSegment> {
  _CompactSegments(this._straight, List<MobileGitGraphSegment> edges)
    : _edges = List.unmodifiable(edges);

  final Uint32List _straight;
  final List<MobileGitGraphSegment> _edges;

  @override
  int get length => _straight.length + _edges.length;

  @override
  set length(int value) => throw UnsupportedError('Immutable graph row');

  MobileGitGraphSegment _straightAt(int index) {
    final encoded = _straight[index];
    final lane = encoded & 1023;
    return MobileGitGraphSegment(
      fromLane: lane,
      toLane: lane,
      fromY: 0,
      toY: 1,
      colorIndex: encoded >> 10,
    );
  }

  @override
  MobileGitGraphSegment operator [](int index) {
    RangeError.checkValidIndex(index, this);
    return index < _straight.length
        ? _straightAt(index)
        : _edges[index - _straight.length];
  }

  @override
  void operator []=(int index, MobileGitGraphSegment value) =>
      throw UnsupportedError('Immutable graph row');

  int _lowerBound(int first) {
    var low = 0;
    var high = _straight.length;
    while (low < high) {
      final mid = (low + high) ~/ 2;
      if ((_straight[mid] & 1023) < first) {
        low = mid + 1;
      } else {
        high = mid;
      }
    }
    return low;
  }

  Iterable<MobileGitGraphSegment> visible(int first, int end) sync* {
    for (var i = _lowerBound(first); i < _straight.length; i++) {
      if ((_straight[i] & 1023) >= end) break;
      yield _straightAt(i);
    }
    for (final edge in _edges) {
      if (math.max(edge.fromLane, edge.toLane) >= first &&
          math.min(edge.fromLane, edge.toLane) < end) {
        yield edge;
      }
    }
  }

  void visitVisible(int first, int end, MobileGitGraphEdgeVisitor visit) {
    for (var i = _lowerBound(first); i < _straight.length; i++) {
      final encoded = _straight[i];
      final lane = encoded & 1023;
      if (lane >= end) break;
      visit(lane, lane, 0.0, 1.0, encoded >> 10);
    }
    for (final edge in _edges) {
      if (math.max(edge.fromLane, edge.toLane) >= first &&
          math.min(edge.fromLane, edge.toLane) < end) {
        visit(
          edge.fromLane,
          edge.toLane,
          edge.fromY,
          edge.toY,
          edge.colorIndex,
        );
      }
    }
  }
}

// Counts each private continuation array only once within a snapshot.
int _newContinuationSlots(
  List<MobileGitGraphSegment> segments,
  Set<Uint32List> counted,
) => segments is _CompactSegments && counted.add(segments._straight)
    ? segments._straight.length
    : 0;

/// Append-only child-before-parent topology. A verified history page extends
/// the existing frontier and reuses all previous immutable row objects.
class MobileGitGraphBuilder {
  static const maxLanes = 1024;
  static const maxRows = 1000;
  static const maxParents = 64;

  final _lanes = SplayTreeMap<int, _Lane>();
  final _pending = <String, int>{};
  final _free = SplayTreeSet<int>();
  final _seen = <String>{};
  final _rows = <MobileGitGraphRow>[];
  int? _continuationLane;
  Uint32List? _continuations;
  int _nextColor = 0;
  int _laneCount = 0;
  bool _valid = true;
  bool _tooWide = false;
  int get processedRows => _rows.length;

  // Rows, compact edge arrays and lanes are immutable. Only the collections
  // forming the frontier must be independently copied for another reader.
  MobileGitGraphBuilder fork() {
    final copy = MobileGitGraphBuilder();
    copy._lanes.addAll(_lanes);
    copy._pending.addAll(_pending);
    copy._free.addAll(_free);
    copy._seen.addAll(_seen);
    copy._rows.addAll(_rows);
    copy._continuationLane = _continuationLane;
    copy._continuations = _continuations;
    copy._nextColor = _nextColor;
    copy._laneCount = _laneCount;
    copy._valid = _valid;
    copy._tooWide = _tooWide;
    return copy;
  }

  MobileGitGraphLayout snapshot() => MobileGitGraphLayout(
    rows: _valid ? List.unmodifiable(_rows) : const [],
    laneCount: _valid ? _laneCount : 0,
    continuingLanes: _valid ? _pending.length : 0,
    valid: _valid,
    tooWide: _tooWide,
  );

  int _allocate(String id, int color, {int? preferred}) {
    final lane = preferred ?? (_free.isEmpty ? _laneCount : _free.first);
    if (lane >= maxLanes) return -1;
    _free.remove(lane);
    _laneCount = math.max(_laneCount, lane + 1);
    _lanes[lane] = _Lane(colorIndex: color);
    if (lane != _continuationLane) _clearContinuations();
    _pending[id] = lane;
    return lane;
  }

  void _clearContinuations() {
    _continuationLane = null;
    _continuations = null;
  }

  Uint32List _continuationsFor(int lane) {
    final saved = _continuations;
    if (_continuationLane == lane && saved != null) return saved;
    final straight = Uint32List(_lanes.length - 1);
    var position = 0;
    for (final entry in _lanes.entries) {
      if (entry.key == lane) continue;
      straight[position++] = (entry.value.colorIndex << 10) | entry.key;
    }
    // Rows and forks may share this view. The writable array never escapes.
    final view = straight.asUnmodifiableView();
    _continuationLane = lane;
    _continuations = view;
    return view;
  }

  void _fail({bool wide = false}) {
    _valid = false;
    _tooWide = wide;
    _rows.clear();
    _lanes.clear();
    _pending.clear();
    _free.clear();
    _seen.clear();
    _clearContinuations();
  }

  /// A verified linear chain ending at the previous first row has exactly
  /// the same lane/color frontier after that first row. Only its incoming
  /// edge changes; every older row and the append frontier can be retained.
  /// Merges/reordering/trimming must instead be laid out from scratch.
  bool tryPrependLinearChain(List<MobileWorkspaceGitCommit> prefix) {
    if (!_valid ||
        prefix.isEmpty ||
        _rows.isEmpty ||
        _rows.length + prefix.length > maxRows) {
      return false;
    }
    final first = _rows.first;
    if (first.lane != 0 ||
        first.colorIndex != 0 ||
        first.segments.any((edge) => edge.fromY == 0)) {
      return false;
    }
    final ids = <String>{};
    for (var i = 0; i < prefix.length; i++) {
      final row = prefix[i];
      final parent = i + 1 < prefix.length ? prefix[i + 1].id : first.commitId;
      if (row.id.isEmpty ||
          !ids.add(row.id) ||
          _seen.contains(row.id) ||
          _pending.containsKey(row.id) ||
          row.parents.length != 1 ||
          row.parents.single != parent) {
        return false;
      }
    }
    final head = MobileGitGraphBuilder()..append(prefix);
    if (!head._valid ||
        head._pending.length != 1 ||
        head._pending[first.commitId] != 0 ||
        head._nextColor != 1 ||
        head._laneCount != 1 ||
        head._lanes[0]?.colorIndex != 0) {
      return false;
    }
    _rows[0] = MobileGitGraphRow(
      commitId: first.commitId,
      lane: first.lane,
      colorIndex: first.colorIndex,
      merge: first.merge,
      segments: List.unmodifiable([
        const MobileGitGraphSegment(
          fromLane: 0,
          toLane: 0,
          fromY: 0,
          toY: 0.5,
          colorIndex: 0,
        ),
        ...first.segments,
      ]),
    );
    _rows.insertAll(0, head._rows);
    _seen.addAll(ids);
    return true;
  }

  void append(Iterable<MobileWorkspaceGitCommit> commits) {
    if (!_valid) return;
    for (final commit in commits) {
      if (commit.id.isEmpty ||
          !_seen.add(commit.id) ||
          commit.parents.any((id) => id.isEmpty || _seen.contains(id)) ||
          commit.parents.toSet().length != commit.parents.length) {
        _fail();
        return;
      }
      if (_rows.length >= maxRows || commit.parents.length > maxParents) {
        _fail(wide: true);
        return;
      }
      final existing = _pending[commit.id];
      final lane = existing ?? _allocate(commit.id, _nextColor++);
      if (lane < 0) {
        _fail(wide: true);
        return;
      }
      final color = _lanes[lane]!.colorIndex;
      final straight = _continuationsFor(lane);
      final edges = <MobileGitGraphSegment>[
        if (existing != null)
          MobileGitGraphSegment(
            fromLane: lane,
            toLane: lane,
            fromY: 0,
            toY: 0.5,
            colorIndex: color,
          ),
      ];
      // The consumed lane is excluded from the current continuation array.
      _lanes.remove(lane);
      _pending.remove(commit.id);
      _free.add(lane);
      for (var index = 0; index < commit.parents.length; index++) {
        final id = commit.parents[index];
        final parentLane =
            _pending[id] ??
            _allocate(
              id,
              index == 0 ? color : _nextColor++,
              preferred: index == 0 ? lane : null,
            );
        if (parentLane < 0) {
          _fail(wide: true);
          return;
        }
        edges.add(
          MobileGitGraphSegment(
            fromLane: lane,
            toLane: parentLane,
            fromY: 0.5,
            toY: 1,
            colorIndex: _lanes[parentLane]!.colorIndex,
          ),
        );
      }
      _rows.add(
        MobileGitGraphRow(
          commitId: commit.id,
          lane: lane,
          colorIndex: color,
          merge: commit.parents.length > 1,
          segments: _CompactSegments(straight, edges),
        ),
      );
    }
  }
}

typedef MobileGitGraphRead = ({
  MobileGitGraphBuilder builder,
  MobileGitGraphLayout layout,
});

/// Presentation-only memo, scoped to the exact cached read and connection.
/// A warm graph does not repeat its topology walk. Each reader owns a private
/// frontier, while all immutable rows and compact edge arrays can be shared.
class MobileGitGraphCache<K> {
  MobileGitGraphCache({DateTime Function()? now}) : _now = now ?? DateTime.now;
  final DateTime Function() _now;
  static const maxEntries = 4;
  static const maxEstimatedBytes = 2 * 1024 * 1024;
  static const maxAge = Duration(minutes: 5);
  final _entries = <K, _GraphEntry>{};

  int get length => _entries.length;

  void _prune() {
    final now = _now();
    _entries.removeWhere(
      (_, entry) =>
          entry.source.target == null ||
          entry.commits.target == null ||
          now.difference(entry.at) >= maxAge,
    );
  }

  MobileGitGraphRead? restore(
    K key,
    Object source,
    List<MobileWorkspaceGitCommit> commits,
  ) {
    _prune();
    final entry = _entries.remove(key);
    if (entry == null ||
        !identical(entry.source.target, source) ||
        !identical(entry.commits.target, commits) ||
        entry.topology.length != commits.length) {
      return null;
    }
    // Protect even callers that constructed a mutable model. The saved
    // topology contains independent parent lists, not references to input.
    for (var i = 0; i < commits.length; i++) {
      final row = commits[i];
      final saved = entry.topology[i];
      if (row.id != saved.$1 || row.parents.length != saved.$2.length) {
        return null;
      }
      for (var j = 0; j < row.parents.length; j++) {
        if (row.parents[j] != saved.$2[j]) return null;
      }
    }
    _entries[key] = entry;
    return (builder: entry.builder.fork(), layout: entry.layout);
  }

  void remember(
    K key,
    Object source,
    List<MobileWorkspaceGitCommit> commits,
    MobileGitGraphBuilder builder,
    MobileGitGraphLayout layout,
  ) {
    _prune();
    _entries.remove(key);
    if (!layout.valid ||
        commits.isEmpty ||
        commits.length != layout.rows.length ||
        builder.processedRows != commits.length) {
      return;
    }
    var bytes =
        512 +
        commits.length * 160 +
        (builder._pending.length + builder._free.length) * 128;
    final countedContinuations = HashSet<Uint32List>.identity();
    for (var i = 0; i < commits.length; i++) {
      final commit = commits[i];
      final row = layout.rows[i];
      if (row.commitId != commit.id) return;
      bytes +=
          2 * commit.id.length +
          commit.parents.fold<int>(0, (sum, id) => sum + 32 + 2 * id.length);
      final segments = row.segments;
      if (segments is _CompactSegments) {
        // Charge each backing allocation only once in this entry. Charge
        // view/backing object overhead as well as the stored lane/color data.
        if (countedContinuations.add(segments._straight)) {
          bytes += 64 + segments._straight.length * 4;
        }
        bytes += segments._edges.length * 64;
      } else {
        bytes += segments.length * 64;
      }
      if (bytes > maxEstimatedBytes) return;
    }
    _entries[key] = _GraphEntry(
      WeakReference(source),
      WeakReference(commits),
      [
        for (final commit in commits)
          (commit.id, List<String>.unmodifiable(commit.parents)),
      ],
      builder.fork(),
      layout,
      bytes,
      _now(),
    );
    while (_entries.length > maxEntries ||
        _entries.values.fold<int>(0, (sum, entry) => sum + entry.bytes) >
            maxEstimatedBytes) {
      _entries.remove(_entries.keys.first);
    }
  }

  void invalidate(K key) => _entries.remove(key);
  void invalidateWhere(bool Function(K) test) =>
      _entries.removeWhere((key, _) => test(key));
  void clear() => _entries.clear();
}

class _GraphEntry {
  const _GraphEntry(
    this.source,
    this.commits,
    this.topology,
    this.builder,
    this.layout,
    this.bytes,
    this.at,
  );
  final WeakReference<Object> source;
  final WeakReference<List<MobileWorkspaceGitCommit>> commits;
  final List<(String, List<String>)> topology;
  final MobileGitGraphBuilder builder;
  final MobileGitGraphLayout layout;
  final int bytes;
  final DateTime at;
}

MobileGitGraphLayout layoutMobileGitGraph(
  List<MobileWorkspaceGitCommit> commits,
) {
  final builder = MobileGitGraphBuilder()..append(commits);
  return builder.snapshot();
}
