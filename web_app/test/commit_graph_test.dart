import 'dart:math';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/branch_comparison.dart';
import 'package:alera_web/src/features/workbench/domain/graph_options.dart';
import 'package:alera_web/src/features/workbench/domain/merge_base.dart';
import 'package:alera_web/src/features/workbench/domain/merged_branches.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:flutter_test/flutter_test.dart';

MobileWorkspaceGitCommit _commit(
  String id, [
  List<String> parents = const [],
]) => .new(
  id: id,
  parents: parents,
  summary: id,
  message: id,
  author: 'Someone',
  timestamp: 0,
);

/// Random commits, each above its parents.
List<MobileWorkspaceGitCommit> _random(Random random, int count) => [
  for (var id = 0; id < count; id++)
    _commit('$id', [
      for (final parent in {
        for (var i = 0; i <= random.nextInt(3); i++) id + 1 + random.nextInt(6),
      })
        if (parent < count) '$parent',
    ]),
];

/// The history of [tip], as the Host lists it.
List<MobileWorkspaceGitCommit> _history(
  List<MobileWorkspaceGitCommit> all,
  String tip,
) {
  final reached = reachableFrom(tip, parentsOf(all));
  return [
    for (final commit in all)
      if (reached.contains(commit.id)) commit,
  ];
}

class _Client(final Map<String, List<MobileWorkspaceGitCommit>> branches)
    implements MobileRuntimeClient {
  int requests = 0;

  @override
  Future<MobileWorkspaceGitHistory> loadWorkspaceGitHistoryPage(
    String workspaceId, {
    required MobileGitBranchScope scope,
    MobileGitSelectedBranch? selectedBranch,
    MobileGitHistoryCursor? cursor,
    int limit = 60,
  }) async {
    requests++;
    final commits = branches[selectedBranch!.name]!;
    final from = cursor?.offset ?? 0;
    final to = min(from + limit, commits.length);
    return .new(
      branch: 'main',
      branchScope: scope.wireName,
      commits: commits.sublist(from, to),
      paged: true,
      selectedBranch: selectedBranch,
      truncated: to < commits.length,
      nextCursor: to < commits.length && to < 1000
          ? .new(offset: to, fingerprint: 'a' * 64)
          : null,
    );
  }

  @override
  Object? noSuchMethod(Invocation invocation) =>
      throw UnimplementedError('${invocation.memberName}');
}

Future<WorkbenchDocument> _compare(_Client client) => compareBranches(
  client,
  'w',
  base: const .new(name: 'main', remote: false),
  head: const .new(name: 'topic', remote: false),
);

void main() {
  test('what the graph shows survives a reload', () {
    for (final options in [
      const GraphOptions(),
      const GraphOptions(view: favoriteHistory, merged: .hideGraph),
      const GraphOptions(view: headHistory, head: true),
      GraphOptions(
        view: branchHistory('origin/topic', remote: true),
        merged: .hideNames,
        mergedInto: 'release',
      ),
    ]) {
      final read = GraphOptions.fromJson(options.toJson());
      expect(
        (read.view, read.head, read.merged, read.mergedInto),
        (options.view, options.head, options.merged, options.mergedInto),
      );
    }
    expect(GraphOptions.fromJson('head').view, headHistory);
  });

  test('merged commits take one lane and none is left out', () {
    final commits = [
      _commit('topic', ['b']),
      _commit('merge', ['b', 'side']),
      _commit('side', ['a']),
      _commit('b', ['a']),
      _commit('a', ['older']),
    ];
    final merged = reachableFrom('merge', parentsOf(commits));
    expect(merged, {'merge', 'b', 'side', 'a', 'older'});
    final lane = onOneLane(commits, merged);
    expect(
      {for (final commit in lane) commit.id: commit.parents},
      {
        'topic': ['b'],
        'merge': ['side'],
        'side': ['b'],
        'b': ['a'],
        'a': ['older'],
      },
    );
    expect((MobileGitGraphBuilder()..append(lane)).snapshot().valid, isTrue);
  });

  test('a loaded part of the history says exactly what is merged', () {
    final random = Random(1);
    for (var round = 0; round < 200; round++) {
      final all = _random(random, 60);
      final loaded = all.sublist(0, 30);
      final tip = '${random.nextInt(30)}';
      final exact = reachableFrom(tip, parentsOf(all));
      final known = reachableFrom(tip, parentsOf(loaded));
      for (final commit in loaded) {
        expect(known.contains(commit.id), exact.contains(commit.id));
      }
    }
  });

  test('a sure merge base has no newer shared commit', () {
    final random = Random(2);
    var sure = 0;
    for (var round = 0; round < 2000; round++) {
      final all = _random(random, 60);
      final parents = parentsOf(all);
      final (a, b) = ('${random.nextInt(8)}', '${random.nextInt(8)}');
      final shared = reachableFrom(a, parents)
        ..retainAll(reachableFrom(b, parents));
      final best = {
        for (final id in shared)
          if (!shared.any(
            (other) =>
                other != id && reachableFrom(other, parents).contains(id),
          ))
            id,
      };
      final (ours, theirs) = (_history(all, a), _history(all, b));
      final found = findMergeBase(
        ours.sublist(0, 1 + random.nextInt(ours.length)),
        theirs.sublist(0, 1 + random.nextInt(theirs.length)),
      );
      if (found.sure) {
        sure++;
        expect(best, contains(found.commit));
      }
      final whole = findMergeBase(ours, theirs);
      expect(whole.commit, best.isEmpty ? isNull : isIn(best));
      expect(whole.sure, best.isNotEmpty);
    }
    expect(sure, greaterThan(200));
  });

  test('two branches are compared from where they separated', () async {
    final trunk = [
      for (var id = 0; id < 700; id++) _commit('m$id', ['m${id + 1}']),
      _commit('m700'),
    ];
    final client = _Client({
      'main': trunk,
      'topic': [
        _commit('t0', ['t1']),
        _commit('t1', ['m250']),
        ...trunk.skip(250),
      ],
    });
    final document = await _compare(client);
    expect(
      (document.commit, document.baseCommit, document.kept),
      ('t0', 'm250', true),
    );
    expect(document.isComparison && document.isWholeCommit, isTrue);
    expect(client.requests, lessThan(9));

    // A branch that main already contains changed nothing.
    client.branches['topic'] = trunk.sublist(80);
    final merged = await _compare(client);
    expect((merged.commit, merged.baseCommit), ('m80', 'm80'));

    client.branches['topic'] = [_commit('x')];
    await expectLater(
      _compare(client),
      throwsA(
        isStateError.having(
          (error) => error.message,
          'message',
          contains('common Git ancestor'),
        ),
      ),
    );
  });

  test('branches that separated beyond the listed history say so', () async {
    final trunk = [
      for (var id = 0; id < 3000; id++) _commit('m$id', ['m${id + 1}']),
    ];
    final client = _Client({'main': trunk, 'topic': trunk.sublist(2000)});
    await expectLater(
      _compare(client),
      throwsA(
        isStateError.having(
          (error) => error.message,
          'message',
          contains('too long ago'),
        ),
      ),
    );
  });
}
