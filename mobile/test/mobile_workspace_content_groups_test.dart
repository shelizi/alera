import 'dart:async';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_content_groups.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_content_search_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

MobileWorkspaceContentHit hit(String path, int line) =>
    MobileWorkspaceContentHit(
      relativePath: path,
      line: line,
      column: 1,
      matched: 'needle',
      before: '',
      after: '',
      textSha256: 'a' * 64,
    );

class Cursor implements MobileWorkspaceContentCursorClient {
  final requests = <int>[];
  final responses = <Completer<MobileWorkspaceContentCursorPage>>[];
  int starts = 0;
  int cancels = 0;
  static const session = MobileWorkspaceContentCursorSession(
    id: '12345678-1234-1234-1234-123456789abc',
    workspaceId: 'ws',
  );
  @override
  bool get supportsWorkspaceContentCursor => true;
  @override
  Future<MobileWorkspaceContentCursorSession> startWorkspaceContentCursor({
    required String workspaceId,
    required String query,
    bool caseSensitive = false,
  }) async {
    starts++;
    return session;
  }

  @override
  Future<MobileWorkspaceContentCursorPage> nextWorkspaceContentCursor(
    MobileWorkspaceContentCursorSession session,
    int page,
  ) {
    expect(session, same(Cursor.session));
    requests.add(page);
    final response = Completer<MobileWorkspaceContentCursorPage>();
    responses.add(response);
    return response.future;
  }

  @override
  Future<void> cancelWorkspaceContentCursor(
    MobileWorkspaceContentCursorSession session,
  ) async {
    cancels++;
  }
}

MobileWorkspaceContentCursorPage page(
  List<MobileWorkspaceContentHit> items,
  int total, {
  bool done = false,
}) => MobileWorkspaceContentCursorPage(
  result: MobileWorkspaceContentSearchResult(
    items: items,
    scannedFiles: total,
    skippedFiles: 0,
    limited: false,
  ),
  totalMatches: total,
  done: done,
);

void main() {
  test('list groups by exact path across noncontiguous pages', () {
    final groups = MobileContentGroups([
      hit('src/main.rs', 1),
      hit('tests/main.rs', 2),
      hit('src/main.rs', 3),
      hit('src/Main.rs', 4),
      hit('src2/main.rs', 5),
    ]);
    expect(groups.fileCount, 4);
    final rows = groups.rows(tree: false, isCollapsed: (_) => false);
    expect(
      rows
          .where((r) => r.kind == MobileContentRowKind.file)
          .map((r) => (r.path, r.matchCount)),
      [
        ('src/main.rs', 2),
        ('tests/main.rs', 1),
        ('src/Main.rs', 1),
        ('src2/main.rs', 1),
      ],
    );
    expect(rows.where((r) => r.hitIndex != null).map((r) => r.hitIndex), [
      0,
      2,
      1,
      3,
      4,
    ]);
    expect(rows.map((r) => r.key).toSet().length, rows.length);
    final collapsed = groups.rows(
      tree: false,
      isCollapsed: (key) => key == mobileContentFileKey('src/main.rs'),
    );
    expect(collapsed.where((r) => r.hitIndex != null).map((r) => r.hitIndex), [
      1,
      3,
      4,
    ]);
  });

  test('tree separates directory prefixes and retains exact deep paths', () {
    final deep = '${List.generate(30, (i) => 'd$i').join('/')}/leaf.rs';
    final groups = MobileContentGroups([
      hit('root.rs', 1),
      hit('src/a.rs', 2),
      hit('src/nested/a.rs', 3),
      hit('src2/a.rs', 4),
      hit(deep, 5),
    ]);
    final rows = groups.rows(tree: true, isCollapsed: (_) => false);
    expect(
      rows
          .singleWhere((r) => r.key == mobileContentDirectoryKey('src'))
          .matchCount,
      2,
    );
    expect(
      rows
          .singleWhere((r) => r.key == mobileContentDirectoryKey('src2'))
          .matchCount,
      1,
    );
    final deepFile = rows.singleWhere(
      (r) => r.key == mobileContentFileKey(deep),
    );
    expect(deepFile.depth, MobileContentGroups.maxTreeDepth);
    expect(deepFile.path, deep);
    expect(deepFile.label, endsWith('/leaf.rs'));
    final collapsed = groups.rows(
      tree: true,
      isCollapsed: (key) => key == mobileContentDirectoryKey('src'),
    );
    expect(
      collapsed.where((r) => r.hitIndex != null).map((r) => r.hitIndex).toSet(),
      {0, 3, 4},
    );
    expect(
      collapsed.any((r) => r.key == mobileContentDirectoryKey('src/nested')),
      false,
    );
    final list = groups.rows(
      tree: false,
      isCollapsed: (key) => key == mobileContentDirectoryKey('src'),
    );
    expect(list.where((r) => r.hitIndex != null).length, 5);
  });

  test('incremental groups reuse rows and update only new tree ancestors', () {
    final first = hit('src/a.rs', 1);
    final groups = MobileContentGroups([first, hit('tests/b.rs', 2)]);
    final before = groups.rows(tree: true, isCollapsed: (_) => false);
    final listBefore = groups.rows(tree: false, isCollapsed: (_) => false);
    final oldRow = before.singleWhere((r) => r.hitIndex == 0);
    final oldListRow = listBefore.singleWhere((r) => r.hitIndex == 0);
    final deep = '${List.generate(30, (i) => 'd$i').join('/')}/leaf.rs';
    groups.append([
      hit('src/a.rs', 3),
      hit('src/new/c.rs', 4),
      hit(deep, 5),
      hit('tests/b.rs', 6),
    ]);
    expect(groups.hitCount, 6);
    expect(groups.fileCount, 4);
    final after = groups.rows(tree: true, isCollapsed: (_) => false);
    expect(after.singleWhere((r) => r.hitIndex == 0), same(oldRow));
    expect(
      after
          .singleWhere((r) => r.key == mobileContentDirectoryKey('src'))
          .matchCount,
      3,
    );
    expect(
      after
          .singleWhere((r) => r.key == mobileContentDirectoryKey('tests'))
          .matchCount,
      2,
    );
    expect(
      after.singleWhere((r) => r.path == deep && r.hitIndex == 4).depth,
      MobileContentGroups.maxTreeDepth + 1,
    );
    expect(
      after.where((r) => r.hitIndex != null).map((r) => r.hitIndex).toSet(),
      {0, 1, 2, 3, 4, 5},
    );
    final listAfter = groups.rows(tree: false, isCollapsed: (_) => false);
    expect(listAfter.singleWhere((r) => r.hitIndex == 0), same(oldListRow));
    expect(listAfter.where((r) => r.hitIndex != null).map((r) => r.hitIndex), [
      0,
      2,
      1,
      5,
      3,
      4,
    ]);
    expect(
      before
          .singleWhere((r) => r.key == mobileContentDirectoryKey('src'))
          .matchCount,
      1,
      reason: 'old projections are not mutated',
    );
    final collapsed = groups.rows(
      tree: true,
      isCollapsed: (key) => key == mobileContentDirectoryKey('src'),
    );
    expect(
      collapsed.where((r) => r.hitIndex != null).map((r) => r.hitIndex).toSet(),
      {1, 4, 5},
    );
    final expanded = groups.rows(tree: true, isCollapsed: (_) => false);
    expect(expanded.singleWhere((r) => r.hitIndex == 0), same(oldRow));
    groups.append([]);
    expect(groups.hitCount, 6);
  });

  test('4000 paged hits are assigned once and existing match rows are reused', () {
    const total = 4000;
    const pageSize = 64;
    final items = List.generate(total, (i) => hit('src/f${i % 200}.rs', i + 1));
    final incremental = MobileContentGroups([]);
    final rowIdentities = <int, MobileContentResultRow>{};
    var allocated = 0;
    var naiveAllocations = 0;
    for (var start = 0; start < total; start += pageSize) {
      final end = (start + pageSize).clamp(0, total);
      incremental.append(items.getRange(start, end));
      final rows = incremental.rows(tree: true, isCollapsed: (_) => false);
      final actualHits = rows.where((r) => r.hitIndex != null);
      naiveAllocations += end;
      for (final row in actualHits) {
        final previous = rowIdentities.putIfAbsent(row.hitIndex!, () {
          allocated++;
          return row;
        });
        if (!identical(row, previous)) {
          fail('Existing match row was allocated again');
        }
      }
      expect(incremental.hitCount, end);
    }
    final rebuilt = MobileContentGroups(items);
    List<Object?> describe(MobileContentResultRow r) => [
      r.key,
      r.path,
      r.depth,
      r.matchCount,
      r.hitIndex,
      r.label,
      r.collapsed,
    ];
    for (final tree in [false, true]) {
      for (final collapsed in [false, true]) {
        expect(
          incremental
              .rows(tree: tree, isCollapsed: (_) => collapsed)
              .map(describe),
          rebuilt.rows(tree: tree, isCollapsed: (_) => collapsed).map(describe),
        );
      }
    }
    expect(allocated, total);
    expect(naiveAllocations, 128992);
    debugPrint(
      'Paged match-row allocations: rebuilt=$naiveAllocations incremental=$allocated',
    );
  });

  test('4000 results remain stable and fully collapsible', () {
    final groups = MobileContentGroups(
      List.generate(4000, (i) => hit('src/f${i % 200}.rs', i + 1)),
    );
    final rows = groups.rows(tree: false, isCollapsed: (_) => false);
    expect(rows.length, 4200);
    expect(rows.map((r) => r.key).toSet().length, 4200);
    expect(groups.rows(tree: false, isCollapsed: (_) => true).length, 200);
    expect(
      groups.rows(tree: true, isCollapsed: (_) => true).single.matchCount,
      4000,
    );
  });

  testWidgets(
    'collapse survives appended pages, tree toggle and exact hit selection',
    (tester) async {
      final client = Cursor();
      final opened = <MobileWorkspaceContentHit>[];
      final first = hit('src/main.rs', 10);
      final second = hit('tests/main.rs', 20);
      final third = hit('src/main.rs', 30);
      final fourth = hit('lib/main.rs', 40);
      await tester.pumpWidget(
        MaterialApp(
          home: WorkspaceContentSearchScreen(
            workspaceId: 'ws',
            cursorClient: client,
            search: (_, _) async => throw StateError('legacy search'),
            openHit: (value) async => opened.add(value),
            quickOpen: () async {},
          ),
        ),
      );
      await tester.enterText(find.byType(TextField), 'needle');
      await tester.pump();
      await tester.tap(find.byTooltip('Search workspace'));
      await tester.pump();
      expect(client.requests, [0]);
      client.responses[0].complete(page([first, second], 2));
      await tester.pumpAndSettle();
      expect(find.text('2 files'), findsOneWidget);
      final file = find.byKey(
        ValueKey(mobileContentFileKey(first.relativePath)),
      );
      await tester.tap(file);
      await tester.pumpAndSettle();
      expect(find.byKey(ValueKey(mobileContentHitKey(0))), findsNothing);
      await tester.ensureVisible(find.text('Load more results'));
      await tester.tap(find.text('Load more results'));
      await tester.pump();
      expect(client.requests, [0, 1]);
      client.responses[1].complete(page([third, fourth], 4, done: true));
      await tester.pumpAndSettle();
      expect(find.text('3 files'), findsOneWidget);
      expect(find.byKey(ValueKey(mobileContentHitKey(2))), findsNothing);
      await tester.ensureVisible(find.byTooltip('Show tree'));
      await tester.tap(find.byTooltip('Show tree'));
      await tester.pumpAndSettle();
      final src = find.byKey(ValueKey(mobileContentDirectoryKey('src')));
      expect(src, findsOneWidget);
      await tester.tap(src);
      await tester.pumpAndSettle();
      expect(file, findsNothing);
      await tester.tap(src);
      await tester.pumpAndSettle();
      expect(file, findsOneWidget);
      expect(find.byKey(ValueKey(mobileContentHitKey(2))), findsNothing);
      await tester.tap(file);
      await tester.pumpAndSettle();
      final thirdRow = find.byKey(ValueKey(mobileContentHitKey(2)));
      await tester.ensureVisible(thirdRow);
      await tester.tap(thirdRow);
      await tester.pumpAndSettle();
      expect(opened.single, same(third));
      await tester.ensureVisible(find.byTooltip('Collapse all results'));
      await tester.tap(find.byTooltip('Collapse all results'));
      await tester.pumpAndSettle();
      expect(find.byKey(ValueKey(mobileContentHitKey(0))), findsNothing);
      expect(
        find.byKey(ValueKey(mobileContentDirectoryKey('src'))),
        findsOneWidget,
      );
      await tester.tap(find.byTooltip('Show list'));
      await tester.pumpAndSettle();
      expect(file, findsOneWidget);
      expect(thirdRow, findsNothing);
      await tester.tap(find.byTooltip('Expand all results'));
      await tester.pumpAndSettle();
      expect(thirdRow, findsOneWidget);
      expect(client.starts, 1);
      expect(client.requests, [0, 1]);
      expect(client.cancels, 1);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'legacy result display virtualizes large lists and fits narrow screen',
    (tester) async {
      tester.view.physicalSize = const Size(320, 640);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final items = List.generate(200, (i) => hit('src/main.rs', i + 1));
      await tester.pumpWidget(
        MaterialApp(
          home: WorkspaceContentSearchScreen(
            search: (_, _) async => MobileWorkspaceContentSearchResult(
              items: items,
              scannedFiles: 1,
              skippedFiles: 0,
              limited: false,
            ),
            openHit: (_) async {},
            quickOpen: () async {},
          ),
        ),
      );
      await tester.enterText(find.byType(TextField), 'needle');
      await tester.pump();
      await tester.tap(find.byTooltip('Search workspace'));
      await tester.pumpAndSettle();
      expect(find.byKey(ValueKey(mobileContentHitKey(0))), findsOneWidget);
      expect(find.byKey(ValueKey(mobileContentHitKey(199))), findsNothing);
      expect(find.byType(ListTile).evaluate().length, lessThan(30));
      await tester.tap(find.byTooltip('Collapse all results'));
      await tester.pumpAndSettle();
      expect(find.byType(ListTile), findsNothing);
      await tester.tap(find.byTooltip('Show tree'));
      await tester.pumpAndSettle();
      expect(
        find.byKey(ValueKey(mobileContentDirectoryKey('src'))),
        findsOneWidget,
      );
      await tester.tap(find.byTooltip('Expand all results'));
      await tester.pumpAndSettle();
      expect(find.byKey(ValueKey(mobileContentHitKey(0))), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );
}
