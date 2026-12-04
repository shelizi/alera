import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_graph.dart';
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
