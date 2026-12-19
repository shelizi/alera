import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_graph.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';

MobileWorkspaceGitCommit commit(String id, List<String> parents) =>
    MobileWorkspaceGitCommit(
      id: id,
      summary: id,
      message: id,
      author: 'Test',
      timestamp: 0,
      parents: parents,
    );

Set<(int, int)> boundary(MobileGitGraphRow row, {required bool bottom}) => {
  for (final segment in row.segments)
    if (bottom ? segment.toY == 1 : segment.fromY == 0)
      bottom
          ? (segment.toLane, segment.colorIndex)
          : (segment.fromLane, segment.colorIndex),
};

void main() {
  test('dense graph reuses append buffers and fits the exact warm cache', () {
    final commits = [
      for (var i = 0; i < 14; i++)
        commit('merge-$i', [
          i == 13 ? 'chain-0' : 'merge-${i + 1}',
          for (var j = 0; j < 63; j++) 'side-$i-$j',
        ]),
      for (var i = 0; i < 886; i++)
        commit('chain-$i', [i == 885 ? 'tail' : 'chain-${i + 1}']),
    ];
    final builder = MobileGitGraphBuilder()..append(commits.take(400));
    final firstPage = builder.snapshot();
    for (var start = 400; start < commits.length; start += 100) {
      builder.append(commits.skip(start).take(100));
    }
    final layout = builder.snapshot();
    final cold = layoutMobileGitGraph(commits);
    final host = Object();
    final cache = MobileGitGraphCache<String>();
    cache.remember('saved-safe-ref', host, commits, builder, layout);
    final reopened = cache.restore('saved-safe-ref', host, commits);
    debugPrint(
      'Dense graph storage: cold ${cold.allocatedContinuationSlots} slots; '
      'five appends ${layout.allocatedContinuationSlots - firstPage.allocatedContinuationSlots} new slots; '
      'warm cache hit ${reopened != null}',
    );
    expect(cold.valid, isTrue);
    expect(cold.laneCount, 883);
    expect(cold.allocatedContinuationSlots, lessThan(12000));
    expect(layout.allocatedContinuationSlots, cold.allocatedContinuationSlots);
    expect(
      layout.allocatedContinuationSlots,
      firstPage.allocatedContinuationSlots,
    );
    for (var i = 0; i < firstPage.rows.length; i++) {
      expect(layout.rows[i], same(firstPage.rows[i]));
    }
    expect(reopened?.layout, same(layout));
    expect(cache.restore('different-ref', host, commits), isNull);

    // Extending a restored frontier must safely invalidate a memo that no
    // longer represents the same lane colors or excluded lane.
    final tail = [
      commit('tail', ['new-main', 'new-side']),
      commit('new-main', ['new-base']),
      commit('new-side', ['new-base']),
      commit('new-base', []),
    ];
    final restored = reopened!;
    restored.builder.append(tail);
    final incremental = restored.builder.snapshot();
    final rebuilt = layoutMobileGitGraph([...commits, ...tail]);
    expect(builder.processedRows, commits.length);
    expect(incremental.laneCount, rebuilt.laneCount);
    expect(incremental.continuingLanes, rebuilt.continuingLanes);
    final indexes = [
      0,
      13,
      14,
      399,
      400,
      499,
      500,
      599,
      600,
      699,
      700,
      799,
      800,
      899,
      900,
      901,
      902,
      903,
    ];
    List<(int, int, double, double, int)> paintOrder(
      MobileGitGraphRow row,
      int first,
    ) {
      final edges = <(int, int, double, double, int)>[];
      row.visitVisibleSegments(first, 12, (a, b, y, z, color) {
        edges.add((a, b, y, z, color));
      });
      return edges;
    }

    for (final i in indexes) {
      final actual = incremental.rows[i];
      final expected = rebuilt.rows[i];
      expect(
        (actual.commitId, actual.lane, actual.colorIndex, actual.merge),
        (expected.commitId, expected.lane, expected.colorIndex, expected.merge),
      );
      for (final lane in [0, 430, 875]) {
        expect(paintOrder(actual, lane), paintOrder(expected, lane));
      }
      if (i + 1 < incremental.rows.length) {
        expect(
          boundary(incremental.rows[i], bottom: true),
          boundary(incremental.rows[i + 1], bottom: false),
        );
      }
    }
    // The tail creates a new lane, paints its new color straight through the
    // following row, then changes the excluded lane for the crossing edge.
    expect(paintOrder(incremental.rows[901], 883), [(883, 883, 0.0, 1.0, 883)]);
    expect(paintOrder(incremental.rows[902], 883), [
      (883, 883, 0.0, 0.5, 883),
      (883, 0, 0.5, 1.0, 0),
    ]);
    expect(paintOrder(incremental.rows[903], 883), isEmpty);
    expect(cache.restore('saved-safe-ref', Object(), commits), isNull);
  });

  test('direct graph paint traversal matches clipped edge objects in exact order', () {
    final commits = [
      for (var i = 0; i < 8; i++)
        commit('merge$i', [
          i == 7 ? 'chain0' : 'merge${i + 1}',
          for (var j = 0; j < 63; j++) 'branch$i-$j',
        ]),
      for (var i = 0; i < 92; i++)
        commit('chain$i', i == 91 ? ['tail'] : ['chain${i + 1}']),
    ];
    final builder = MobileGitGraphBuilder()..append(commits);
    final layout = builder.snapshot();
    expect(layout.valid, isTrue);
    expect(layout.laneCount, 505);
    var continuations = 0;
    var callbacks = 0;
    for (final row in layout.rows) {
      for (final window in [
        (0, 12),
        (12, 12),
        (200, 13),
        (490, 15),
        (505, 8),
      ]) {
        final expected = [
          for (final edge in row.visibleSegments(window.$1, window.$2))
            (edge.fromLane, edge.toLane, edge.fromY, edge.toY, edge.colorIndex),
        ];
        final actual = <(int, int, double, double, int)>[];
        row.visitVisibleSegments(window.$1, window.$2, (a, b, y, z, c) {
          actual.add((a, b, y, z, c));
          callbacks++;
          if (a == b && y == 0 && z == 1) continuations++;
        });
        expect(actual, expected);
      }
    }
    // The linear-prepend boundary has explicit (not compact) segments.
    expect(
      builder.tryPrependLinearChain([
        commit('new', ['merge0']),
      ]),
      isTrue,
    );
    final boundary = builder.snapshot().rows[1];
    final actual = <(int, int, double, double, int)>[];
    boundary.visitVisibleSegments(10, 12, (a, b, y, z, c) {
      actual.add((a, b, y, z, c));
    });
    expect(actual, [
      for (final edge in boundary.visibleSegments(10, 12))
        (edge.fromLane, edge.toLane, edge.fromY, edge.toY, edge.colorIndex),
    ]);
    expect(actual, isNotEmpty); // Crossing edges from lane zero still paint.
    boundary.visitVisibleSegments(
      0,
      0,
      (_, _, _, _, _) => fail('empty window'),
    );
    expect(continuations, greaterThan(4000));
    debugPrint(
      'Graph paint parity: $callbacks visible edges; $continuations compact continuations visited without segment-object creation',
    );
  });

  test(
    'warm graph memo reuses complete rows and forks independent frontiers',
    () {
      var now = DateTime(2026, 12, 10);
      final cache = MobileGitGraphCache<String>(now: () => now);
      final host = Object();
      final commits = List<MobileWorkspaceGitCommit>.generate(
        600,
        (i) => commit('c$i', [
          if (i < 599) 'c${i + 1}' else 'tail',
          if (i < 10) 'branch$i',
        ]),
      );
      final first = MobileGitGraphBuilder()..append(commits);
      final layout = first.snapshot();
      cache.remember('head', host, commits, first, layout);
      final a = cache.restore('head', host, commits)!;
      final b = cache.restore('head', host, commits)!;
      expect(a.layout, same(layout));
      expect(b.layout.rows.first, same(layout.rows.first));
      expect(a.builder, isNot(same(b.builder)));
      a.builder.append([commit('tail', [])]);
      expect(a.builder.processedRows, 601);
      expect(b.builder.processedRows, 600);
      expect(first.processedRows, 600);
      expect(
        b.builder.tryPrependLinearChain([
          commit('new', ['c0']),
        ]),
        isTrue,
      );
      expect(b.builder.snapshot().rows[2], same(layout.rows[1]));
      expect(cache.restore('head', host, commits)!.builder.processedRows, 600);
      expect(cache.restore('other-scope', host, commits), isNull);
      expect(cache.restore('head', Object(), commits), isNull);
      cache.remember('head', host, commits, first, layout);
      expect(cache.restore('head', host, List.of(commits)), isNull);
      cache.remember('head', host, commits, first, layout);
      commits[0].parents.add('unexpected-parent');
      expect(cache.restore('head', host, commits), isNull);
      commits[0].parents.removeLast();
      cache.remember('head', host, commits, first, layout);
      now = now.add(const Duration(minutes: 5));
      expect(cache.restore('head', host, commits), isNull);
      for (var i = 0; i < 6; i++) {
        cache.remember('scope-$i', host, commits, first, layout);
      }
      expect(cache.length, lessThanOrEqualTo(4));
      expect(cache.restore('scope-0', host, commits), isNull);
      cache.invalidateWhere((key) => key == 'scope-5');
      expect(cache.restore('scope-5', host, commits), isNull);
      cache.clear();
      expect(cache.length, 0);
    },
  );

  test(
    'verified linear prepend reuses older lanes and matches complete layout',
    () {
      final older = [
        commit('merge', ['left', 'right']),
        commit('left', ['base']),
        commit('right', ['base']),
      ];
      final builder = MobileGitGraphBuilder()..append(older);
      final before = builder.snapshot();
      final prefix = [
        commit('new2', ['new1']),
        commit('new1', ['merge']),
      ];
      expect(builder.tryPrependLinearChain(prefix), isTrue);
      final updated = builder.snapshot();
      expect(updated.rows[3], same(before.rows[1]));
      expect(updated.rows[4], same(before.rows[2]));
      expect(updated.rows[2], isNot(same(before.rows[0])));
      Object describe(MobileGitGraphLayout layout) => [
        layout.laneCount,
        layout.continuingLanes,
        layout.valid,
        for (final row in layout.rows)
          [
            row.commitId,
            row.lane,
            row.colorIndex,
            row.merge,
            [
              for (final edge in row.segments)
                (
                  edge.fromLane,
                  edge.toLane,
                  edge.fromY,
                  edge.toY,
                  edge.colorIndex,
                ),
            ],
          ],
      ];
      // Compare every lane and edge, including the newly connected old head.
      expect(
        describe(updated),
        equals(describe(layoutMobileGitGraph([...prefix, ...older]))),
      );
      final tail = [commit('base', [])];
      builder.append(tail);
      expect(
        describe(builder.snapshot()),
        equals(describe(layoutMobileGitGraph([...prefix, ...older, ...tail]))),
      );
      final stable = builder.snapshot();
      expect(
        builder.tryPrependLinearChain([
          commit('bad', ['new2', 'other']),
        ]),
        isFalse,
      );
      expect(
        builder.tryPrependLinearChain([
          commit('base', ['new2']),
        ]),
        isFalse,
      );
      expect(
        builder.tryPrependLinearChain([
          commit('wrong', ['left']),
        ]),
        isFalse,
      );
      expect(builder.snapshot().rows.first, same(stable.rows.first));
      final second = [
        commit('new3', ['new2']),
      ];
      expect(builder.tryPrependLinearChain(second), isTrue);
      expect(
        describe(builder.snapshot()),
        equals(
          describe(
            layoutMobileGitGraph([...second, ...prefix, ...older, ...tail]),
          ),
        ),
      );
    },
  );

  test('dense 630-branch graph keeps topology with compact continuation rows', () {
    final commits = <MobileWorkspaceGitCommit>[
      for (var i = 0; i < 10; i++)
        commit('merge$i', [
          i == 9 ? 'chain0' : 'merge${i + 1}',
          for (var p = 0; p < 63; p++) 'branch$i-$p',
        ]),
      for (var i = 0; i < 590; i++)
        commit('chain$i', i == 589 ? ['tail'] : ['chain${i + 1}']),
    ];
    final builder = MobileGitGraphBuilder();
    var formerProcessed = 0;
    MobileGitGraphLayout? previous;
    for (var i = 0; i < commits.length; i += 60) {
      builder.append(commits.skip(i).take(60));
      final graph = builder.snapshot();
      expect(graph.valid, isTrue);
      expect(builder.processedRows, i + 60);
      if (previous != null) {
        for (var j = 0; j < previous.rows.length; j++) {
          expect(graph.rows[j], same(previous.rows[j]));
        }
      }
      formerProcessed += graph.rows.length;
      previous = graph;
    }
    final graph = builder.snapshot();
    expect(graph.laneCount, 631);
    expect(graph.continuingLanes, 631);
    final totalSegments = graph.rows.fold(
      0,
      (sum, row) => sum + row.segments.length,
    );
    expect(totalSegments, greaterThan(200000));
    expect(formerProcessed, 3300);
    expect(builder.processedRows, 600);
    final row = graph.rows.last;
    expect(row.visibleSegments(300, 12).length, 12);
    for (final row in graph.rows.take(15)) {
      final all = row.segments.where(
        (edge) =>
            (edge.fromLane >= 300 || edge.toLane >= 300) &&
            (edge.fromLane < 312 || edge.toLane < 312),
      );
      List<Object> describe(Iterable<MobileGitGraphSegment> edges) => [
        for (final e in edges)
          (e.fromLane, e.toLane, e.fromY, e.toY, e.colorIndex),
      ];
      expect(describe(row.visibleSegments(300, 12)), describe(all));
    }
    for (var i = 1; i < graph.rows.length; i++) {
      final a = boundary(graph.rows[i - 1], bottom: true);
      final b = boundary(graph.rows[i], bottom: false);
      if (a.length != b.length || !a.containsAll(b)) {
        fail('Discontinuous lane boundary at row $i');
      }
    }
    expect(() => row.segments[0] = row.segments[0], throwsUnsupportedError);
    debugPrint(
      'Dense graph: $totalSegments logical edges, $formerProcessed -> ${builder.processedRows} processed rows',
    );
  });

  test('incremental graph rejects invalid new parent without altering old snapshot', () {
    final builder = MobileGitGraphBuilder()
      ..append([
        commit('a', ['b']),
      ]);
    final previous = builder.snapshot();
    builder.append([
      commit('b', ['a']),
    ]);
    expect(builder.snapshot().valid, isFalse);
    expect(previous.rows.single.commitId, 'a');
    expect(previous.continuingLanes, 1);
  });

  test(
    'large graph falls back safely instead of allocating unbounded lanes',
    () {
      final graph = layoutMobileGitGraph([
        for (var index = 0; index < 20; index++)
          commit('merge$index', [
            for (var parent = 0; parent < 64; parent++) 'p$index-$parent',
          ]),
      ]);
      expect(graph.valid, false);
      expect(graph.tooWide, true);
      expect(graph.rows, isEmpty);
    },
  );

  test(
    'diamond merge preserves child-parent lanes and exact row boundaries',
    () {
      final graph = layoutMobileGitGraph([
        commit('merge', ['left', 'right']),
        commit('left', ['root']),
        commit('right', ['root']),
        commit('root', []),
      ]);
      expect(graph.valid, true);
      expect(graph.laneCount, 2);
      expect(graph.rows.map((row) => row.lane), [0, 0, 1, 0]);
      expect(graph.rows.first.merge, true);
      expect(
        graph.rows.first.segments
            .where((edge) => edge.fromY == 0.5)
            .map((edge) => edge.toLane),
        [0, 1],
      );
      expect(
        graph.rows[2].segments.any(
          (edge) => edge.fromLane == 1 && edge.toLane == 0 && edge.toY == 1,
        ),
        true,
      );
      for (var index = 0; index + 1 < graph.rows.length; index++) {
        expect(
          boundary(graph.rows[index], bottom: true),
          boundary(graph.rows[index + 1], bottom: false),
        );
      }
      expect(graph.continuingLanes, 0);
      expect(boundary(graph.rows.last, bottom: true), isEmpty);
    },
  );

  test('missing parents keep distinct continuation lanes, not false roots', () {
    final graph = layoutMobileGitGraph([
      commit('merge', ['left', 'outside-right']),
      commit('left', ['outside-left']),
    ]);
    expect(graph.laneCount, 2);
    expect(graph.continuingLanes, 2);
    expect(boundary(graph.rows.last, bottom: true), hasLength(2));
  });

  test(
    'wide octopus graph retains every pending lane and reuses empty slots',
    () {
      final parents = ['merge-2', ...List.generate(7, (i) => 'a$i')];
      final graph = layoutMobileGitGraph([
        commit('merge-1', parents),
        commit('merge-2', List.generate(8, (i) => 'b$i')),
        for (var i = 0; i < 7; i++) commit('a$i', []),
        for (var i = 0; i < 8; i++) commit('b$i', []),
      ]);
      expect(graph.valid, true);
      expect(graph.laneCount, 15);
      expect(graph.rows.map((row) => row.lane).toSet(), hasLength(15));
      expect(graph.continuingLanes, 0);
      for (var index = 0; index + 1 < graph.rows.length; index++) {
        expect(
          boundary(graph.rows[index], bottom: true),
          boundary(graph.rows[index + 1], bottom: false),
        );
      }
    },
  );

  test(
    'invalid duplicate or non-topological input is rejected, empty is valid',
    () {
      for (final input in [
        [
          commit('a', ['a']),
        ],
        [
          commit('a', []),
          commit('b', ['a']),
        ],
        [commit('a', []), commit('a', [])],
        [
          commit('a', ['p', 'p']),
        ],
        [commit('', [])],
      ]) {
        final graph = layoutMobileGitGraph(input);
        expect(graph.valid, false);
        expect(graph.rows, isEmpty);
      }
      expect(layoutMobileGitGraph([]).valid, true);
      expect(layoutMobileGitGraph([]).laneCount, 0);
    },
  );
}
