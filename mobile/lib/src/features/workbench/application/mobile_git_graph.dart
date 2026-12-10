import 'dart:collection';
import 'dart:math' as math;
import 'dart:typed_data';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';

/// Coordinates use lane indexes and fractional row heights. The complete
/// parent topology is computed before painting any row or clipping lanes.
class const MobileGitGraphSegment({
  required final int fromLane,
  required final int toLane,
  required final double fromY,
  required final double toY,
  required final int colorIndex,
});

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
}

class const MobileGitGraphLayout({
  required final List<MobileGitGraphRow> rows,
  required final int laneCount,
  required final int continuingLanes,
  final bool valid = true,
  final bool tooWide = false,
});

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

  Iterable<MobileGitGraphSegment> visible(int first, int end) sync* {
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
    for (var i = low; i < _straight.length; i++) {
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
}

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
  int _nextColor = 0;
  int _laneCount = 0;
  bool _valid = true;
  bool _tooWide = false;
  int get processedRows => _rows.length;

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
    _pending[id] = lane;
    return lane;
  }

  void _fail({bool wide = false}) {
    _valid = false;
    _tooWide = wide;
    _rows.clear();
    _lanes.clear();
    _pending.clear();
    _free.clear();
    _seen.clear();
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
      final straight = Uint32List(_lanes.length - 1);
      var position = 0;
      for (final entry in _lanes.entries) {
        if (entry.key == lane) continue;
        straight[position++] = (entry.value.colorIndex << 10) | entry.key;
      }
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

MobileGitGraphLayout layoutMobileGitGraph(
  List<MobileWorkspaceGitCommit> commits,
) {
  final builder = MobileGitGraphBuilder()..append(commits);
  return builder.snapshot();
}
