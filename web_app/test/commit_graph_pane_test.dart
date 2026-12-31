import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/workbench_place_controller.dart';
import 'package:alera_web/src/features/workbench/presentation/commit_row.dart';
import 'package:alera_web/src/features/workbench/presentation/tab_strip.dart';
import 'package:alera_web/src/features/workbench/presentation/terminal_area.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'sidebar_fixture.dart' show fixtureHost;
import 'workbench_tabs_fixture.dart';

String _id(int number) =>
    number.toRadixString(16).padLeft(4, '0').padRight(40, '0');

/// `main` is checked out 230 commits below the newest one, which only `topic`
/// has. `old` was merged into `main`.
class _GraphClient() extends TabsClient {
  this : super([terminalTab('one')]);

  static const _count = 400;
  static const _head = 230;
  var favorites = <String>['topic'];
  final asked = <(MobileGitBranchScope, String?)>[];
  final patches = <String>[];
  final changes = StreamController<MobileRuntimeEvent>.broadcast();

  @override
  Stream<MobileRuntimeEvent> get events => changes.stream;

  final refs = [
    MobileWorkspaceGitRef(name: 'main', commitId: _id(_head), remote: false),
    MobileWorkspaceGitRef(name: 'old', commitId: _id(_head + 2), remote: false),
    MobileWorkspaceGitRef(name: 'topic', commitId: _id(0), remote: false),
    for (var i = 0; i < 680; i++)
      MobileWorkspaceGitRef(
        name: 'work/branch-$i',
        commitId: _id(1 + i % 200),
        remote: false,
      ),
  ];

  @override
  bool get supportsProjectGitFavorites => true;
  @override
  bool get supportsWorkspaceGitFullContext => false;
  @override
  bool get supportsWorkspaceGitDiffArea => true;

  @override
  Future<MobileProjectBranchFavorites> loadProjectGitFavorites(
    String projectId,
  ) async => .new(scopeKey: '', branches: favorites);

  @override
  Future<MobileProjectBranchFavorites> compareAndSetProjectGitFavorites({
    required String projectId,
    required MobileProjectBranchFavorites expected,
    required List<String> value,
  }) async => .new(scopeKey: '', branches: favorites = value);

  @override
  Future<MobileWorkspaceGitHistory> loadWorkspaceGitHistoryPage(
    String workspaceId, {
    required MobileGitBranchScope scope,
    MobileGitSelectedBranch? selectedBranch,
    MobileGitHistoryCursor? cursor,
    int limit = 60,
  }) async {
    final name = scope == .head ? 'main' : selectedBranch?.name;
    asked.add((scope, selectedBranch?.name));
    final shown = [
      for (final ref in refs)
        if (name == null
            ? scope == .all || favorites.contains(ref.name)
            : scope != .head && ref.name == name)
          ref,
    ];
    final tip = name == null
        ? 0
        : int.parse(
            refs.firstWhere((ref) => ref.name == name).commitId.substring(0, 4),
            radix: 16,
          );
    final from = tip + (cursor?.offset ?? 0);
    final to = (from + limit).clamp(0, _count);
    return .new(
      branch: 'main',
      branchScope: scope.wireName,
      paged: true,
      selectedBranch: selectedBranch,
      refs: shown,
      commits: [
        for (var i = from; i < to; i++)
          .new(
            id: _id(i),
            parents: [if (i + 1 < _count) _id(i + 1)],
            summary: 'Commit $i',
            message: 'Commit $i',
            author: 'Someone',
            timestamp: 1700000000 - i,
          ),
      ],
      truncated: to < _count,
      nextCursor: to < _count
          ? .new(offset: to - tip, fingerprint: 'a' * 64)
          : null,
    );
  }

  @override
  Future<MobileWorkspaceGitComparison> compareWorkspaceGitBranchCommits({
    required String workspaceId,
    String? baseCommit,
    required String targetCommit,
  }) async => .new(
    baseCommit: baseCommit,
    targetCommit: targetCommit,
    items: const [
      .new(relativePath: 'lib/a.txt', status: 'modified'),
      .new(relativePath: 'lib/b.txt', status: 'added'),
    ],
    truncated: false,
  );

  @override
  Future<MobileWorkspaceGitRevisionPatch> loadWorkspaceGitBranchRevisionPatch({
    required String workspaceId,
    String? baseCommit,
    required String targetCommit,
    required String relativePath,
    bool fullContext = false,
  }) async {
    patches.add('$baseCommit..$targetCommit $relativePath');
    return .new(
      baseCommit: baseCommit,
      targetCommit: targetCommit,
      relativePath: relativePath,
      patch: '@@ -1 +1 @@\n-before $relativePath\n+after $relativePath\n',
      truncated: false,
    );
  }
}

Future<void> _settle(WidgetTester tester) async {
  for (var frame = 0; frame < 10; frame++) {
    await tester.pump(const Duration(milliseconds: 100));
  }
}

Future<void> _tap(WidgetTester tester, Finder finder) async {
  await tester.tap(finder);
  await _settle(tester);
}

Future<_GraphClient> _open(WidgetTester tester) async {
  tester.view
    ..physicalSize = const Size(1200, 700)
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  final client = _GraphClient();
  await tester.pumpWidget(tabsApp(client));
  ProviderScope.containerOf(tester.element(find.byType(TerminalArea)))
      .read(workbenchPlaceControllerProvider.notifier)
    ..openHost(fixtureHost)
    ..openWorkspace(tabsWorkspace)
    ..openDocument(tabsWorkspace, .commitGraph);
  await _settle(tester);
  return client;
}

CommitRow _row(WidgetTester tester, int number) => tester.widget(
  find.byWidgetPredicate(
    (widget) => widget is CommitRow && widget.commit.id == _id(number),
  ),
);

List<String> _titles(WidgetTester tester) => [
  for (final tab in tester.widget<TabStrip>(find.byType(TabStrip)).tabs)
    tab.title,
];

void main() {
  testWidgets('the graph starts at the commit that is checked out', (
    tester,
  ) async {
    final client = await _open(tester);
    expect(_row(tester, 230).head, isTrue);
    expect(
      tester.getCenter(find.text('Commit 230')).dy,
      moreOrLessEquals(
        tester.getRect(find.byType(ListView).last).center.dy,
        epsilon: 2,
      ),
    );
    // Nothing but the history had to be read for the menus.
    expect(client.asked.toSet(), {(MobileGitBranchScope.all, null)});

    // Scrolling away is not undone by more commits or another tab.
    await tester.drag(find.text('Commit 230'), const Offset(0, 300));
    await _settle(tester);
    final moved = tester.getCenter(find.text('Commit 230')).dy;
    await _tap(tester, find.text('one'));
    await _tap(tester, find.text('Commit Graph'));
    expect(tester.getCenter(find.text('Commit 230')).dy, moved);
  });

  testWidgets('one branch, HEAD or the favorites can be shown alone', (
    tester,
  ) async {
    final client = await _open(tester);
    Future<void> choose(String from, String to, {String? search}) async {
      await _tap(tester, find.text(from).first);
      if (search != null) {
        await tester.enterText(find.byType(TextField), search);
        await _settle(tester);
      }
      await _tap(tester, find.text(to).last);
    }

    client.asked.clear();
    await choose('All Branches', 'work/branch-150', search: 'BRANCH-150');
    expect(
      client.asked,
      contains((MobileGitBranchScope.all, 'work/branch-150')),
    );
    expect(
      _row(tester, 151).refs.map((ref) => ref.name),
      contains('work/branch-150'),
    );

    await choose('work/branch-150', 'Favorite Branches (1)');
    expect(client.asked.last.$1, MobileGitBranchScope.favorites);
    expect(_row(tester, 0).refs.map((ref) => ref.name), ['topic']);

    // Another favorite reads the history again.
    client.asked.clear();
    await _tap(tester, find.text('Favorite Branches').first);
    await tester.enterText(find.byType(TextField), 'branch-7');
    await _settle(tester);
    await _tap(tester, find.byTooltip('Add to Favorites').first);
    expect(client.favorites, ['topic', 'work/branch-7']);
    expect(client.asked, contains((MobileGitBranchScope.favorites, null)));
    expect(find.byTooltip('Remove from Favorites'), findsOneWidget);

    // So does one that an Agent or another app added.
    client.asked.clear();
    client.favorites = ['topic', 'work/branch-7', 'work/branch-70'];
    client.changes.add(const MobileRuntimeEvent('gitFavoritesChanged', {}));
    await _settle(tester);
    expect(client.asked, contains((MobileGitBranchScope.favorites, null)));
    expect(find.byTooltip('Remove from Favorites'), findsNWidgets(2));
    await tester.enterText(find.byType(TextField), '');
    await _settle(tester);
    await _tap(tester, find.text('HEAD'));
    expect(client.asked.last.$1, MobileGitBranchScope.head);

    // The choice is still there when the tab is shown again.
    await _tap(tester, find.text('one'));
    await _tap(tester, find.text('Commit Graph'));
    expect(find.text('HEAD'), findsOneWidget);
  });

  testWidgets('merged branches can be left out', (tester) async {
    await _open(tester);
    List<String> names() => [
      for (final ref in _row(tester, 232).refs) ref.name,
    ];
    expect(names(), ['old']);
    await _tap(tester, find.text('Show All'));
    await _tap(tester, find.text('Hide Merged Names'));
    expect(names(), isEmpty);
    expect(_row(tester, 230).refs.single.name, 'main');
    expect(find.text('Merged Into: main'), findsOneWidget);

    // `main` is not merged into `old`, and `old` is what it is measured by.
    await _tap(tester, find.text('Merged Into: main'));
    await tester.enterText(find.byType(TextField), 'old');
    await _settle(tester);
    await _tap(tester, find.text('old').last);
    expect(names(), ['old']);
    expect(_row(tester, 230).refs.single.name, 'main');
  });

  testWidgets('a commit opens all its changes in a tab of its own', (
    tester,
  ) async {
    final client = await _open(tester);
    await _tap(tester, find.text('Commit 230'));
    await _tap(tester, find.text('Commit Graph'));
    await _tap(tester, find.text('Commit 231'));
    expect(_titles(tester), [
      'one',
      'Commit Graph',
      'Commit ${_id(230).substring(0, 7)}',
      'Commit ${_id(231).substring(0, 7)}',
    ]);
    // The first file is shown, and the others are read when they are wanted.
    expect(find.text('2 files'), findsOneWidget);
    expect(client.patches.last, '${_id(232)}..${_id(231)} lib/a.txt');
    expect(client.patches, hasLength(2));
    await _tap(tester, find.text('b.txt'));
    expect(client.patches.last, endsWith('lib/b.txt'));
    await _tap(tester, find.text('All changes').first);
    expect(find.text('lib/a.txt'), findsOneWidget);
    expect(find.text('lib/b.txt'), findsOneWidget);
    expect(find.text('1/2'), findsNothing);
    expect(find.text('0/2'), findsOneWidget);
    await _tap(tester, find.byTooltip('Next Difference'));
    await _tap(tester, find.byTooltip('Next Difference'));
    expect(find.text('2/2'), findsOneWidget);
    // It is remembered with the tab.
    await _tap(tester, find.text('one'));
    await _tap(
      tester,
      find.descendant(
        of: find.byType(TabStrip),
        matching: find.text(_titles(tester).last),
      ),
    );
    expect(find.text('lib/b.txt'), findsOneWidget);

    await tester.enterText(find.byType(TextField), 'a.t');
    await _settle(tester);
    expect(find.text('b.txt'), findsNothing);
    await tester.enterText(find.byType(TextField), '');
    await _tap(tester, find.byTooltip('Added Files'));
    expect(find.text('a.txt'), findsNothing);
    expect(find.text('b.txt'), findsOneWidget);
  });

  testWidgets('two branches are compared in one tab', (tester) async {
    final client = await _open(tester);
    await _tap(tester, find.text('Compare Branches'));
    // `main` is the base and checked out, so the next one is proposed.
    expect(find.text('main'), findsWidgets);
    await _tap(tester, find.byKey(const ValueKey('Compare branch')));
    await tester.enterText(find.byType(TextField), 'topic');
    await _settle(tester);
    await _tap(tester, find.text('topic').last);
    await _tap(tester, find.text('Compare'));
    expect(_titles(tester).last, 'Compare main...topic');
    expect(find.text('main ... topic'), findsOneWidget);
    expect(client.patches.last, '${_id(230)}..${_id(0)} lib/a.txt');

    // New commits are compared in the same tab.
    client.refs[2] = .new(name: 'topic', commitId: _id(5), remote: false);
    await _tap(tester, find.text('Update Comparison'));
    expect(_titles(tester), hasLength(3));
    expect(client.patches.last, '${_id(230)}..${_id(5)} lib/a.txt');
  });
}
