import 'dart:math' as math;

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
});

class const MobileGitGraphLayout({
  required final List<MobileGitGraphRow> rows,
  required final int laneCount,
  required final int continuingLanes,
  final bool valid = true,
  final bool tooWide = false,
});

class const _Lane({
  required final String commitId,
  required final int colorIndex,
});

/// HEAD-reachable, child-before-parent history supplied by the Host. Reuse
/// empty lanes without moving active lanes so row boundaries always line up.
/// Unknown parents keep a continuation lane instead of being drawn as roots.
MobileGitGraphLayout layoutMobileGitGraph(
  List<MobileWorkspaceGitCommit> commits,
) {
  const invalid = MobileGitGraphLayout(
    rows: [],
    laneCount: 0,
    continuingLanes: 0,
    valid: false,
  );
  const tooWide = MobileGitGraphLayout(
    rows: [],
    laneCount: 0,
    continuingLanes: 0,
    valid: false,
    tooWide: true,
  );
  // Keep dense merge histories from materializing an unbounded row × lane matrix.
  const maxLanesBudget = 1024;
  const maxSegmentsBudget = 200000;
  var segmentCount = 0;
  final seen = <String>{};
  for (final commit in commits) {
    if (commit.id.isEmpty ||
        !seen.add(commit.id) ||
        commit.parents.any((id) => id.isEmpty || seen.contains(id)) ||
        commit.parents.toSet().length != commit.parents.length) {
      return invalid;
    }
  }

  final lanes = <_Lane?>[];
  final rows = <MobileGitGraphRow>[];
  var nextColor = 0;
  var maxLanes = 0;

  int find(String id) => lanes.indexWhere((lane) => lane?.commitId == id);
  int allocate(String id, int color, {int? preferred}) {
    var index = preferred ?? lanes.indexOf(null);
    if (index < 0) index = lanes.length;
    final entry = _Lane(commitId: id, colorIndex: color);
    if (index == lanes.length) {
      lanes.add(entry);
    } else {
      assert(lanes[index] == null);
      lanes[index] = entry;
    }
    return index;
  }

  for (final commit in commits) {
    if (lanes.length > maxLanesBudget ||
        segmentCount + lanes.length + commit.parents.length + 1 >
            maxSegmentsBudget) {
      return tooWide;
    }
    final existing = find(commit.id);
    final lane = existing < 0 ? allocate(commit.id, nextColor++) : existing;
    final color = lanes[lane]!.colorIndex;
    final segments = <MobileGitGraphSegment>[
      for (var index = 0; index < lanes.length; index++)
        if (lanes[index] != null && index != lane)
          MobileGitGraphSegment(
            fromLane: index,
            toLane: index,
            fromY: 0,
            toY: 1,
            colorIndex: lanes[index]!.colorIndex,
          ),
      if (existing >= 0)
        MobileGitGraphSegment(
          fromLane: lane,
          toLane: lane,
          fromY: 0,
          toY: 0.5,
          colorIndex: color,
        ),
    ];
    lanes[lane] = null;

    for (var index = 0; index < commit.parents.length; index++) {
      final parentId = commit.parents[index];
      var parentLane = find(parentId);
      if (parentLane < 0) {
        // First-parent continuity takes priority. Every additional parent
        // receives its own stable lane unless already pending.
        parentLane = allocate(
          parentId,
          index == 0 ? color : nextColor++,
          preferred: index == 0 ? lane : null,
        );
      }
      segments.add(
        MobileGitGraphSegment(
          fromLane: lane,
          toLane: parentLane,
          fromY: 0.5,
          toY: 1,
          colorIndex: lanes[parentLane]!.colorIndex,
        ),
      );
    }
    if (lanes.length > maxLanesBudget) return tooWide;
    segmentCount += segments.length;
    maxLanes = math.max(maxLanes, lanes.length);
    rows.add(
      MobileGitGraphRow(
        commitId: commit.id,
        lane: lane,
        colorIndex: color,
        merge: commit.parents.length > 1,
        segments: List.unmodifiable(segments),
      ),
    );
  }
  return MobileGitGraphLayout(
    rows: List.unmodifiable(rows),
    laneCount: maxLanes,
    continuingLanes: lanes.whereType<_Lane>().length,
  );
}
