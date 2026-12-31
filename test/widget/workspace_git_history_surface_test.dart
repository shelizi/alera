import 'dart:async';
import 'dart:io';

import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/features/projects/domain/project.dart';
import 'package:alera/src/features/workbench/application/workbench_state.dart';
import 'package:alera/src/features/workbench/application/mcp_preview_snapshot.dart';
import 'package:alera/src/features/workbench/application/mcp_editor_snapshot.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_history_surface.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:alera/src/shared/infra/git/git_history_graph.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../unit/fake_git_backend.dart';
import 'workspace_git_history_surface_test_harness.dart';

void main() {
  testWidgets('MCP reads loaded Git History only and does not query Git', (
    tester,
  ) async {
    final tab = gitHistoryTab();
    final backend = gitHistoryBackend([
      GitHistoryItem(
        id: 'abc123',
        parentIds: ['parent123'],
        subject: 'Loaded graph subject',
        message: 'Loaded graph subject\n\n編譯😀 unique history message',
        author: 'Developer',
        timestamp: DateTime.utc(2026, 8, 10),
        references: const [
          GitHistoryItemRef(
            id: 'refs/heads/topic',
            name: 'topic',
            revision: 'abc123',
          ),
        ],
      ),
    ]);
    final repository = GitHistoryFakeWorkbenchRepository()..tabs.add(tab);
    await pumpGitHistorySurface(
      tester,
      backend: backend,
      repository: repository,
    );
    await tester.pumpAndSettle();
    final element = tester.element(find.byType(WorkspaceGitHistorySurface));
    final workspace = (element.widget as WorkspaceGitHistorySurface).workspace;
    final registry = ProviderScope.containerOf(
      element,
      listen: false,
    ).read(mcpPreviewRegistryProvider);
    final calls = backend.calls.length;
    final snapshot = registry.snapshot(workspace, tab)!;
    expect(snapshot.dirty, isFalse);
    expect(snapshot.text, contains('Commit: abc123'));
    expect(snapshot.text, contains('Parents: parent123'));
    expect(snapshot.text, contains('Ref: topic'));
    final hit = inspectMcpEditorText(
      text: snapshot.text,
      dirty: snapshot.dirty,
      action: 'search_editor_tab',
      arguments: {'query': '編譯😀 unique history message'},
    );
    expect(hit?['found'], isTrue);
    expect(backend.calls.length, calls, reason: 'MCP must not query Git');
    final wrong = WorkspaceTabRecord(
      id: tab.id,
      workspaceId: tab.workspaceId,
      kind: tab.kind,
      title: tab.title,
      createdAt: tab.createdAt,
      updatedAt: tab.updatedAt,
      payload: {workspaceTabGitDiffRootPayloadKey: 'nested'},
    );
    expect(registry.snapshot(workspace, wrong), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
    expect(registry.snapshot(workspace, tab), isNull);
  });

  testWidgets('compare and merged visibility controls share right-side group', (
    tester,
  ) async {
    final backend = gitHistoryBackend(<GitHistoryItem>[
      gitHistoryCommit('c1', parents: <String>[], subject: 'Only Commit'),
    ]);
    final repository = GitHistoryFakeWorkbenchRepository()
      ..tabs.add(gitHistoryTab());

    await pumpGitHistorySurface(
      tester,
      backend: backend,
      repository: repository,
    );
    await tester.pumpAndSettle();

    final group = find.byKey(
      const ValueKey<String>('git-history-right-branch-actions'),
    );
    final merged = find.byKey(
      const ValueKey<String>('git-history-merged-visibility-menu'),
    );
    final compare = find.byKey(
      const ValueKey<String>('git-history-compare-branches'),
    );
    final surface = tester.getRect(find.byType(WorkspaceGitHistorySurface));
    final refresh = tester.getRect(find.byTooltip('Refresh Commits'));
    final actions = tester.getRect(group);

    expect(find.descendant(of: group, matching: merged), findsOneWidget);
    expect(find.descendant(of: group, matching: compare), findsOneWidget);
    expect(actions.right, closeTo(surface.right - 50, 1));
    expect(actions.center.dx, greaterThan(surface.center.dx));
    expect(
      tester.getRect(merged).right,
      lessThan(tester.getRect(compare).left),
    );
    expect(tester.getRect(compare).right, lessThan(refresh.left));
  });

  testWidgets('compact graph toolbar keeps the right actions usable', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(560, 720);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    final backend = gitHistoryBackend(<GitHistoryItem>[
      gitHistoryCommit('c1', parents: <String>[], subject: 'Only Commit'),
    ]);
    final repository = GitHistoryFakeWorkbenchRepository()
      ..tabs.add(gitHistoryTab());

    await pumpGitHistorySurface(
      tester,
      backend: backend,
      repository: repository,
    );
    await tester.pumpAndSettle();

    final compare = find.byKey(
      const ValueKey<String>('git-history-compare-branches'),
    );
    final merged = find.byKey(
      const ValueKey<String>('git-history-merged-visibility-menu'),
    );
    expect(tester.takeException(), isNull);
    expect(compare, findsOneWidget);
    expect(merged, findsOneWidget);
    final refresh = tester.getRect(find.byTooltip('Refresh Commits'));
    expect(tester.getRect(compare).right, lessThan(refresh.left));
    await tester.tap(merged);
    await tester.pumpAndSettle();
    expect(find.text('Hide Merged Names'), findsOneWidget);
  });

  testWidgets('commit graph refresh stays aligned to the right edge', (
    tester,
  ) async {
    final backend = gitHistoryBackend(<GitHistoryItem>[
      gitHistoryCommit('c1', parents: <String>[], subject: 'Only Commit'),
    ]);
    final repository = GitHistoryFakeWorkbenchRepository()
      ..tabs.add(gitHistoryTab());

    await pumpGitHistorySurface(
      tester,
      backend: backend,
      repository: repository,
    );
    await tester.pumpAndSettle();

    final surface = tester.getRect(find.byType(WorkspaceGitHistorySurface));
    final refresh = tester.getRect(find.byTooltip('Refresh Commits'));
    expect(refresh.center.dy, closeTo(surface.top + 22, 1));
    expect(refresh.right, closeTo(surface.right - 12, 1));
  });

  testWidgets(
    'file graph queries the file across all branches and renders branch lanes',
    (tester) async {
      final backend = gitHistoryBackend([
        gitHistoryCommit(
          'feature',
          parents: ['root'],
          subject: 'Feature File Change',
        ),
        gitHistoryCommit(
          'main',
          parents: ['root'],
          subject: 'Main File Change',
        ),
        gitHistoryCommit('root', parents: [], subject: 'File Created'),
      ]);
      final tab = gitHistoryTab().copyWith(
        payload: {workspaceTabGitHistoryFilePathPayloadKey: 'lib/main.dart'},
      );
      await pumpGitHistorySurface(
        tester,
        backend: backend,
        repository: GitHistoryFakeWorkbenchRepository(),
        tab: tab,
      );
      await tester.pumpAndSettle();
      final call = backend.calls.singleWhere(
        (call) => call.method == 'history',
      );
      expect(call.args['filePath'], 'lib/main.dart');
      expect(call.args['includeAllRefs'], isTrue);
      expect(find.text('lib/main.dart'), findsOneWidget);
      expect(find.text('Feature File Change'), findsOneWidget);
      expect(find.text('Main File Change'), findsOneWidget);
      expect(find.text('All Branches'), findsOneWidget);
      final graph = buildGitHistoryViewModelsFromItems(
        backend.gitHistoryResult.items,
      );
      expect(graph.any((item) => item.outputSwimlanes.length > 1), isTrue);
    },
  );

  test('collapses older merged history onto one target lane', () {
    final source = <GitHistoryItem>[
      gitHistoryCommit(
        'm5',
        parents: <String>['m4', 'f2'],
        subject: 'Newest Merge',
      ),
      gitHistoryCommit('f2', parents: <String>['f1'], subject: 'Feature 2'),
      gitHistoryCommit('f1', parents: <String>['m3'], subject: 'Feature 1'),
      gitHistoryCommit(
        'm4',
        parents: <String>['m3', 'g2'],
        subject: 'Older Merge',
      ),
      gitHistoryCommit('g2', parents: <String>['g1'], subject: 'Old Feature 2'),
      gitHistoryCommit('g1', parents: <String>['m2'], subject: 'Old Feature 1'),
      gitHistoryCommit('m3', parents: <String>['m2'], subject: 'Main 3'),
      gitHistoryCommit('m2', parents: <String>['m1'], subject: 'Main 2'),
      gitHistoryCommit('m1', parents: <String>[], subject: 'Main 1'),
    ];

    final collapsed = collapseGitHistoryOntoTargetLane(
      source,
      targetRevision: 'm5',
    );

    expect(collapsed.map((item) => item.parentIds).toList(), <List<String>>[
      <String>['f2'],
      <String>['f1'],
      <String>['m4'],
      <String>['g2'],
      <String>['g1'],
      <String>['m3'],
      <String>['m2'],
      <String>['m1'],
      <String>[],
    ]);

    final viewModels = buildGitHistoryViewModelsFromItems(collapsed);
    for (final viewModel in viewModels) {
      expect(
        viewModel.inputSwimlanes.map((node) => node.id).toSet().length,
        viewModel.inputSwimlanes.length,
      );
      expect(
        viewModel.outputSwimlanes.map((node) => node.id).toSet().length,
        viewModel.outputSwimlanes.length,
      );
      expect(viewModel.inputSwimlanes.length, lessThanOrEqualTo(1));
      expect(viewModel.outputSwimlanes.length, lessThanOrEqualTo(1));
    }
  });
  testWidgets('highlights the current HEAD row and branch ref', (tester) async {
    const currentRef = GitHistoryItemRef(
      id: 'refs/heads/main',
      name: 'main',
      revision: 'c1',
      category: GitHistoryRefCategory.branches,
    );
    final backend = FakeGitBackend()
      ..gitHistoryResult = GitHistoryResult(
        currentRef: currentRef,
        items: <GitHistoryItem>[
          gitHistoryCommit(
            'c1',
            parents: <String>[],
            subject: 'Current Commit',
            references: const <GitHistoryItemRef>[currentRef],
          ),
        ],
        hasIncomingChanges: false,
        hasOutgoingChanges: false,
        hasMore: false,
        limit: 200,
      );
    final repository = GitHistoryFakeWorkbenchRepository()
      ..tabs.add(gitHistoryTab());

    await pumpGitHistorySurface(
      tester,
      backend: backend,
      repository: repository,
    );
    await tester.pumpAndSettle();

    expect(
      find.byKey(const ValueKey<String>('git-history-head-row-c1')),
      findsOneWidget,
    );
    expect(
      find.byKey(
        const ValueKey<String>('git-history-current-ref-refs/heads/main'),
      ),
      findsOneWidget,
    );
  });

  testWidgets('initial graph centers HEAD when newer commits are above it', (
    tester,
  ) async {
    const currentRef = GitHistoryItemRef(
      id: 'refs/heads/main',
      name: 'main',
      revision: 'commit-30',
      category: GitHistoryRefCategory.branches,
    );
    final items = <GitHistoryItem>[
      for (var index = 0; index < 50; index++)
        gitHistoryCommit(
          'commit-$index',
          parents: index == 49 ? <String>[] : <String>['commit-${index + 1}'],
          subject: 'Commit $index',
          references: index == 30
              ? const <GitHistoryItemRef>[currentRef]
              : const <GitHistoryItemRef>[],
        ),
    ];
    final backend = FakeGitBackend()
      ..gitHistoryResult = GitHistoryResult(
        currentRef: currentRef,
        items: items,
        hasIncomingChanges: false,
        hasOutgoingChanges: false,
        hasMore: false,
        limit: 200,
      );
    final repository = GitHistoryFakeWorkbenchRepository()
      ..tabs.add(gitHistoryTab());
    await pumpGitHistorySurface(
      tester,
      backend: backend,
      repository: repository,
    );
    await tester.pumpAndSettle();

    final scroll = tester.widget<ListView>(find.byType(ListView)).controller!;
    expect(scroll.offset, greaterThan(500));
    expect(
      find.byKey(const ValueKey('git-history-head-row-commit-30')),
      findsOneWidget,
    );
  });

  testWidgets('initial graph loads more pages until HEAD is visible', (
    tester,
  ) async {
    const currentRef = GitHistoryItemRef(
      id: 'refs/heads/main',
      name: 'main',
      revision: 'old-head',
      category: GitHistoryRefCategory.branches,
    );
    final firstPage = <GitHistoryItem>[
      for (var index = 0; index < 40; index++)
        gitHistoryCommit(
          'new-$index',
          parents: <String>['new-${index + 1}'],
          subject: 'New $index',
        ),
    ];
    final secondPage = <GitHistoryItem>[
      gitHistoryCommit(
        'old-head',
        parents: const <String>[],
        subject: 'Current HEAD',
        references: const <GitHistoryItemRef>[currentRef],
      ),
    ];
    final backend = FakeGitBackend()
      ..gitHistoryResultQueue.add(
        Future.value(
          GitHistoryResult(
            currentRef: currentRef,
            items: firstPage,
            hasIncomingChanges: false,
            hasOutgoingChanges: false,
            hasMore: true,
            limit: 200,
          ),
        ),
      )
      ..gitHistoryResultQueue.add(Future.value(gitHistoryResult(secondPage)));
    final repository = GitHistoryFakeWorkbenchRepository()
      ..tabs.add(gitHistoryTab());
    await pumpGitHistorySurface(
      tester,
      backend: backend,
      repository: repository,
    );
    await tester.pumpAndSettle();

    final historyCalls = backend.calls
        .where((call) => call.method == 'history')
        .toList();
    expect(historyCalls, hasLength(2));
    expect(historyCalls.last.args['offset'], firstPage.length);
    final scroll = tester.widget<ListView>(find.byType(ListView)).controller!;
    expect(
      scroll.offset,
      greaterThan(0),
      reason: 'HEAD page must cause an initial scroll',
    );
    expect(
      find.byKey(const ValueKey('git-history-head-row-old-head')),
      findsOneWidget,
    );
  });

  testWidgets('commit graph tab loads all-branch history into the list', (
    tester,
  ) async {
    final backend = gitHistoryBackend(<GitHistoryItem>[
      gitHistoryCommit('c2', parents: <String>['c1'], subject: 'Second Commit'),
      gitHistoryCommit(
        'c1',
        parents: <String>['c0'],
        subject: 'First Commit',
        author: 'Alera Dev',
        references: const <GitHistoryItemRef>[
          GitHistoryItemRef(id: 'refs/heads/main', name: 'main'),
        ],
      ),
    ]);
    final repository = GitHistoryFakeWorkbenchRepository()
      ..tabs.add(gitHistoryTab());

    await pumpGitHistorySurface(
      tester,
      backend: backend,
      repository: repository,
    );
    await tester.pumpAndSettle();

    final historyCalls = backend.calls
        .where((call) => call.method == 'history')
        .toList();
    expect(historyCalls, hasLength(1));
    expect(historyCalls.single.args['includeAllRefs'], isTrue);
    expect(historyCalls.single.args['limit'], 200);
    expect(historyCalls.single.args['offset'], isNull);
    expect(historyCalls.single.args['path'], '/tmp/project');

    expect(find.text('Commits'), findsOneWidget);
    expect(find.text('Second Commit'), findsOneWidget);
    expect(find.text('First Commit'), findsOneWidget);
    expect(find.text('main'), findsOneWidget);
    expect(find.text('Alera Dev'), findsOneWidget);
    final branchRect = tester.getRect(find.text('main'));
    final subjectRect = tester.getRect(find.text('First Commit'));
    expect(branchRect.left, lessThan(subjectRect.left));
    expect(find.byTooltip('main'), findsOneWidget);
  });
  testWidgets('scrolling to the end pages history in by offset', (
    tester,
  ) async {
    // Enough rows to overflow the viewport so the scroll listener, not the
    // short-page eager loader, drives the second request.
    final pageOne = <GitHistoryItem>[
      for (var index = 0; index < 30; index += 1)
        gitHistoryCommit(
          'page1-$index',
          parents: <String>['page1-${index + 1}'],
          subject: 'Page One $index',
        ),
    ];
    final pageTwo = <GitHistoryItem>[
      gitHistoryCommit(
        'page2-0',
        parents: <String>[],
        subject: 'Page Two Root',
      ),
    ];
    // The fake consumes queued results in call order, so page one goes first.
    final backend = FakeGitBackend()
      ..gitHistoryResultQueue.add(
        Future.value(gitHistoryResult(pageOne, hasMore: true)),
      )
      ..gitHistoryResultQueue.add(
        Future.value(gitHistoryResult(pageTwo, hasMore: false)),
      );
    final repository = GitHistoryFakeWorkbenchRepository()
      ..tabs.add(gitHistoryTab());

    await pumpGitHistorySurface(
      tester,
      backend: backend,
      repository: repository,
    );
    await tester.pumpAndSettle();

    expect(find.text('Page One 0'), findsOneWidget);

    await tester.drag(
      find.byType(ListView),
      const Offset(0, -2000),
      warnIfMissed: false,
    );
    await tester.pumpAndSettle();

    final historyCalls = backend.calls
        .where((call) => call.method == 'history')
        .toList();
    expect(historyCalls, hasLength(2));
    expect(historyCalls.last.args['offset'], pageOne.length);
    expect(historyCalls.last.args['includeAllRefs'], isTrue);

    // The appended row sits below the lazily built viewport; scroll again to
    // bring it into view before asserting on it.
    await tester.drag(
      find.byType(ListView),
      const Offset(0, -2000),
      warnIfMissed: false,
    );
    await tester.pumpAndSettle();
    expect(find.text('Page Two Root'), findsOneWidget);
  });
  testWidgets('HEAD perspective is first and roots the graph at HEAD', (
    tester,
  ) async {
    final backend =
        gitHistoryBackend(<GitHistoryItem>[
            gitHistoryCommit('c1', parents: <String>[], subject: 'Only Commit'),
          ])
          ..sourceBranches = <String>['feature', 'main', 'origin/main']
          ..headBranch = 'HEAD';
    final repository = GitHistoryFakeWorkbenchRepository()
      ..tabs.add(gitHistoryTab());

    await pumpGitHistorySurface(
      tester,
      backend: backend,
      repository: repository,
    );
    await tester.pumpAndSettle();

    await tester.tap(find.text('All Branches'));
    await tester.pumpAndSettle();

    final headItem = find.byKey(
      const ValueKey<String>('git-history-head-perspective'),
    );
    final allBranchesItem = find.widgetWithText(MenuItemButton, 'All Branches');
    expect(headItem, findsOneWidget);
    expect(find.text('HEAD'), findsOneWidget);
    expect(allBranchesItem, findsOneWidget);
    expect(
      tester.getRect(headItem).top,
      lessThan(tester.getRect(allBranchesItem).top),
    );

    await tester.tap(headItem);
    await tester.pumpAndSettle();

    final historyCalls = backend.calls
        .where((call) => call.method == 'history')
        .toList();
    expect(historyCalls, hasLength(2));
    expect(historyCalls.last.args['includeAllRefs'], isFalse);
    expect(historyCalls.last.args['baseRef'], 'HEAD');
    expect(historyCalls.last.args['offset'], isNull);
    expect(repository.tabs.single.gitHistoryAllBranches, isFalse);
    expect(repository.tabs.single.gitHistorySelectedRef, 'HEAD');
    expect(find.text('HEAD'), findsOneWidget);
    expect(
      backend.calls.where((call) => call.method == 'switchBranch'),
      isEmpty,
    );
  });

  testWidgets('branch perspective dropdown reloads history without checkout', (
    tester,
  ) async {
    final backend =
        gitHistoryBackend(<GitHistoryItem>[
            gitHistoryCommit('c1', parents: <String>[], subject: 'Only Commit'),
          ])
          ..sourceBranches = <String>['feature', 'main', 'origin/main']
          ..headBranch = 'main';
    final repository = GitHistoryFakeWorkbenchRepository()
      ..tabs.add(gitHistoryTab());

    await pumpGitHistorySurface(
      tester,
      backend: backend,
      repository: repository,
    );
    await tester.pumpAndSettle();

    expect(find.text('All Branches'), findsOneWidget);
    await tester.tap(find.text('All Branches'));
    await tester.pumpAndSettle();
    expect(find.text('feature'), findsOneWidget);
    expect(find.text('main'), findsOneWidget);
    expect(find.text('Current'), findsOneWidget);

    await tester.enterText(
      find.byKey(
        const ValueKey<String>('git-history-branch-perspective-search'),
      ),
      'feat',
    );
    await tester.pumpAndSettle();
    expect(find.text('feature'), findsOneWidget);
    expect(find.text('main'), findsNothing);

    await tester.tap(find.text('feature'));
    await tester.pumpAndSettle();

    final historyCalls = backend.calls
        .where((call) => call.method == 'history')
        .toList();
    expect(historyCalls, hasLength(2));
    expect(historyCalls.last.args['includeAllRefs'], isFalse);
    expect(historyCalls.last.args['baseRef'], 'feature');
    expect(historyCalls.last.args['offset'], isNull);
    expect(repository.tabs.single.gitHistoryAllBranches, isFalse);
    expect(repository.tabs.single.gitHistorySelectedRef, 'feature');
    expect(
      backend.calls.where((call) => call.method == 'switchBranch'),
      isEmpty,
    );
  });
  testWidgets('latest perspective stays saved after an older query completes', (
    tester,
  ) async {
    final backend =
        gitHistoryBackend(<GitHistoryItem>[
            gitHistoryCommit('c1', parents: <String>[], subject: 'Only Commit'),
          ])
          ..headBranch = 'main'
          ..sourceBranches = <String>['main', 'feature'];
    final repository = GitHistoryFakeWorkbenchRepository()
      ..tabs.add(gitHistoryTab());
    await pumpGitHistorySurface(
      tester,
      backend: backend,
      repository: repository,
    );
    await tester.pumpAndSettle();

    await tester.tap(
      find.byKey(const ValueKey('git-history-merged-visibility-menu')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Hide Merged Names'));
    await tester.pumpAndSettle();

    Future<void> settleMenu() async {
      // The new perspective can remain loading while the user opens another
      // menu. Advance the menu animation without waiting for an indeterminate
      // progress indicator to stop.
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      await tester.pump();
    }

    Future<void> selectPerspective(Finder item) async {
      await tester.tap(
        find.byKey(const ValueKey('git-history-branch-perspective-menu')),
      );
      await settleMenu();
      await tester.ensureVisible(item);
      await tester.tap(item);
      await settleMenu();
    }

    await selectPerspective(
      find.byKey(const ValueKey('git-history-head-perspective')),
    );
    expect(find.text('Only Commit'), findsOneWidget);
    final element = tester.element(find.byType(WorkspaceGitHistorySurface));
    final surface = element.widget as WorkspaceGitHistorySurface;
    final registry = ProviderScope.containerOf(
      element,
      listen: false,
    ).read(mcpPreviewRegistryProvider);
    expect(registry.snapshot(surface.workspace, surface.tab), isNotNull);
    final delayed = Completer<GitHistoryResult>();
    backend.gitHistoryResultQueue.add(delayed.future);
    await selectPerspective(
      find.widgetWithText(MenuItemButton, 'All Branches'),
    );
    expect(backend.gitHistoryResultQueue, isEmpty);
    expect(find.text('Only Commit'), findsNothing);
    expect(find.byType(CircularProgressIndicator), findsWidgets);
    expect(registry.snapshot(surface.workspace, surface.tab), isNull);
    await selectPerspective(find.widgetWithText(MenuItemButton, 'feature'));
    await tester.pumpAndSettle();
    expect(repository.tabs.single.gitHistorySelectedRef, 'feature');
    expect(repository.tabs.single.gitHistoryAllBranches, isFalse);
    final historyCount = backend.calls
        .where((call) => call.method == 'history')
        .length;

    delayed.complete(backend.gitHistoryResult);
    await tester.pumpAndSettle();
    expect(repository.tabs.single.gitHistorySelectedRef, 'feature');
    expect(repository.tabs.single.gitHistoryAllBranches, isFalse);
    expect(
      backend.calls.where((call) => call.method == 'history'),
      hasLength(historyCount),
    );
    expect(find.text('feature'), findsOneWidget);
    expect(find.text('Only Commit'), findsOneWidget);
  });

  testWidgets('refresh discovery shares one load with the latest perspective', (
    tester,
  ) async {
    final backend = _DeferredBranchDiscoveryBackend()
      ..sourceBranches = <String>['main', 'feature']
      ..gitHistoryResult = gitHistoryResult([
        gitHistoryCommit('old', parents: [], subject: 'Before refresh'),
      ]);
    final repository = GitHistoryFakeWorkbenchRepository()
      ..tabs.add(gitHistoryTab());
    await pumpGitHistorySurface(
      tester,
      backend: backend,
      repository: repository,
    );
    await tester.pumpAndSettle();
    expect(find.text('Before refresh'), findsOneWidget);
    final element = tester.element(find.byType(WorkspaceGitHistorySurface));
    final surface = element.widget as WorkspaceGitHistorySurface;
    final registry = ProviderScope.containerOf(
      element,
      listen: false,
    ).read(mcpPreviewRegistryProvider);
    expect(registry.snapshot(surface.workspace, surface.tab), isNotNull);

    final pending = Completer<List<String>>();
    backend.branchResults.add(pending);
    final oldHistoryCount = backend.calls
        .where((call) => call.method == 'history')
        .length;
    final refresh = find.byTooltip('Refresh Commits');
    await tester.tap(refresh);
    await tester.pump();
    expect(backend.branchResults, isEmpty);
    // The rows stay on screen, and the reading position with them.
    expect(find.text('Before refresh'), findsOneWidget);
    expect(registry.snapshot(surface.workspace, surface.tab), isNull);
    expect(find.byType(CircularProgressIndicator), findsWidgets);
    final branchCalls = backend.calls
        .where((call) => call.method == 'listBranches')
        .length;
    await tester.tap(refresh, warnIfMissed: false);
    await tester.pump();
    expect(
      backend.calls.where((call) => call.method == 'listBranches'),
      hasLength(branchCalls),
    );

    await tester.tap(
      find.byKey(const ValueKey('git-history-branch-perspective-menu')),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    await tester.tap(
      find.byKey(const ValueKey('git-history-head-perspective')),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    expect(repository.tabs.single.gitHistorySelectedRef, 'HEAD');
    expect(
      backend.calls.where((call) => call.method == 'history'),
      hasLength(oldHistoryCount),
    );
    backend.gitHistoryResult = gitHistoryResult([
      gitHistoryCommit('new', parents: [], subject: 'After refresh'),
    ]);
    pending.complete(['main', 'feature', 'release']);
    await tester.pumpAndSettle();
    final calls = backend.calls
        .where((call) => call.method == 'history')
        .toList();
    expect(calls, hasLength(oldHistoryCount + 1));
    expect(calls.last.args['baseRef'], 'HEAD');
    expect(find.text('After refresh'), findsOneWidget);
    expect(find.text('Before refresh'), findsNothing);
    expect(
      registry.snapshot(surface.workspace, surface.tab)?.text,
      contains('After refresh'),
    );
  });

  testWidgets('closing history stops unfinished branch discovery', (
    tester,
  ) async {
    final pending = Completer<String>();
    final backend = _DeferredBranchDiscoveryBackend()..headResults.add(pending);
    final repository = GitHistoryFakeWorkbenchRepository()
      ..tabs.add(gitHistoryTab());
    await pumpGitHistorySurface(
      tester,
      backend: backend,
      repository: repository,
    );
    await tester.pump();
    expect(backend.headResults, isEmpty);
    expect(
      backend.calls.where((call) => call.method == 'listBranches'),
      isEmpty,
    );
    await tester.pumpWidget(const SizedBox.shrink());
    pending.complete('main');
    await tester.pumpAndSettle();
    expect(
      backend.calls.where((call) => call.method == 'listBranches'),
      isEmpty,
    );
    expect(backend.calls.where((call) => call.method == 'history'), isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('hide merged names keeps commits and graph history visible', (
    tester,
  ) async {
    const mainRef = GitHistoryItemRef(
      id: 'refs/heads/main',
      name: 'main',
      revision: 'm3',
      category: GitHistoryRefCategory.branches,
    );
    const mergedRef = GitHistoryItemRef(
      id: 'refs/heads/feature-merged',
      name: 'feature-merged',
      revision: 'f2',
      category: GitHistoryRefCategory.branches,
    );
    const openRef = GitHistoryItemRef(
      id: 'refs/heads/feature-open',
      name: 'feature-open',
      revision: 'o2',
      category: GitHistoryRefCategory.branches,
    );
    final backend = FakeGitBackend()
      ..sourceBranches = <String>['feature-merged', 'feature-open', 'main']
      ..headBranch = 'main'
      ..ancestorResults[('feature-merged', 'main')] = true
      ..ancestorResults[('feature-open', 'main')] = false
      ..gitHistoryResult = GitHistoryResult(
        currentRef: mainRef,
        items: <GitHistoryItem>[
          gitHistoryCommit(
            'm3',
            parents: <String>['m2', 'f2'],
            subject: 'Main Merge',
            references: const <GitHistoryItemRef>[mainRef],
          ),
          gitHistoryCommit(
            'o2',
            parents: <String>['o1'],
            subject: 'Open Commit 2',
            references: const <GitHistoryItemRef>[openRef],
          ),
          gitHistoryCommit(
            'o1',
            parents: <String>['m2'],
            subject: 'Open Commit 1',
          ),
          gitHistoryCommit(
            'f2',
            parents: <String>['f1'],
            subject: 'Merged Commit 2',
            references: const <GitHistoryItemRef>[mergedRef],
          ),
          gitHistoryCommit(
            'f1',
            parents: <String>['m1'],
            subject: 'Merged Commit 1',
          ),
          gitHistoryCommit('m2', parents: <String>['m1'], subject: 'Main 2'),
          gitHistoryCommit('m1', parents: <String>[], subject: 'Main 1'),
        ],
        hasIncomingChanges: false,
        hasOutgoingChanges: false,
        hasMore: false,
        limit: 200,
      );
    final repository = GitHistoryFakeWorkbenchRepository()
      ..tabs.add(gitHistoryTab());

    await pumpGitHistorySurface(
      tester,
      backend: backend,
      repository: repository,
    );
    await tester.pumpAndSettle();

    expect(find.text('feature-merged'), findsOneWidget);
    expect(find.text('Merged Commit 2'), findsOneWidget);
    await tester.tap(
      find.byKey(const ValueKey<String>('git-history-merged-visibility-menu')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Hide Merged Names'));
    await tester.pumpAndSettle();

    expect(find.text('feature-merged'), findsNothing);
    expect(find.text('feature-open'), findsOneWidget);
    expect(find.text('Merged Commit 2'), findsOneWidget);
    expect(find.text('Merged Commit 1'), findsOneWidget);
    expect(
      backend.calls.where(
        (call) =>
            call.method == 'isAncestor' &&
            call.args['ancestorRef'] == 'feature-merged' &&
            call.args['descendantRef'] == 'main',
      ),
      hasLength(1),
    );
  });

  testWidgets('hide merged graph collapses merged side history', (
    tester,
  ) async {
    const mainRef = GitHistoryItemRef(
      id: 'refs/heads/main',
      name: 'main',
      revision: 'm3',
      category: GitHistoryRefCategory.branches,
    );
    const mergedRef = GitHistoryItemRef(
      id: 'refs/heads/feature-merged',
      name: 'feature-merged',
      revision: 'f2',
      category: GitHistoryRefCategory.branches,
    );
    const openRef = GitHistoryItemRef(
      id: 'refs/heads/feature-open',
      name: 'feature-open',
      revision: 'o2',
      category: GitHistoryRefCategory.branches,
    );
    final backend = FakeGitBackend()
      ..sourceBranches = <String>['feature-merged', 'feature-open', 'main']
      ..headBranch = 'main'
      ..ancestorResults[('feature-merged', 'main')] = true
      ..ancestorResults[('feature-open', 'main')] = false
      ..gitHistoryResult = GitHistoryResult(
        currentRef: mainRef,
        items: <GitHistoryItem>[
          gitHistoryCommit(
            'm3',
            parents: <String>['m2', 'f2'],
            subject: 'Main Merge',
            references: const <GitHistoryItemRef>[mainRef],
          ),
          gitHistoryCommit(
            'o2',
            parents: <String>['o1'],
            subject: 'Open Commit 2',
            references: const <GitHistoryItemRef>[openRef],
          ),
          gitHistoryCommit(
            'o1',
            parents: <String>['m2'],
            subject: 'Open Commit 1',
          ),
          gitHistoryCommit(
            'f2',
            parents: <String>['f1'],
            subject: 'Merged Commit 2',
            references: const <GitHistoryItemRef>[mergedRef],
          ),
          gitHistoryCommit(
            'f1',
            parents: <String>['m1'],
            subject: 'Merged Commit 1',
          ),
          gitHistoryCommit('m2', parents: <String>['m1'], subject: 'Main 2'),
          gitHistoryCommit('m1', parents: <String>[], subject: 'Main 1'),
        ],
        hasIncomingChanges: false,
        hasOutgoingChanges: false,
        hasMore: false,
        limit: 200,
      );
    final repository = GitHistoryFakeWorkbenchRepository()
      ..tabs.add(gitHistoryTab());

    await pumpGitHistorySurface(
      tester,
      backend: backend,
      repository: repository,
    );
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey<String>('git-history-merged-visibility-menu')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Hide Merged Graph'));
    await tester.pumpAndSettle();

    expect(find.text('Merged Commit 2'), findsOneWidget);
    expect(find.text('Merged Commit 1'), findsOneWidget);
    expect(find.text('feature-merged'), findsNothing);
    expect(find.text('Open Commit 2'), findsOneWidget);
    expect(find.text('Open Commit 1'), findsOneWidget);
    expect(find.text('feature-open'), findsOneWidget);
    expect(find.text('Main Merge'), findsOneWidget);
    expect(find.text('Main 2'), findsOneWidget);
    expect(find.text('Main 1'), findsOneWidget);
  });

  testWidgets('older merged-target result cannot overwrite a newer selection', (
    tester,
  ) async {
    const mainRef = GitHistoryItemRef(
      id: 'refs/heads/main',
      name: 'main',
      revision: 'm1',
      category: GitHistoryRefCategory.branches,
    );
    const featureRef = GitHistoryItemRef(
      id: 'refs/heads/feature',
      name: 'feature',
      revision: 'f1',
      category: GitHistoryRefCategory.branches,
    );
    const releaseRef = GitHistoryItemRef(
      id: 'refs/heads/release',
      name: 'release',
      revision: 'r1',
      category: GitHistoryRefCategory.branches,
    );
    final older = Completer<bool>();
    final newer = Completer<bool>();
    final backend = _DeferredMergedAncestorBackend()
      ..sourceBranches = <String>['feature', 'main', 'release']
      ..headBranch = 'main'
      ..ancestorResults[('feature', 'main')] = false
      ..ancestorResults[('release', 'main')] = false
      ..ancestorResults[('main', 'release')] = false
      ..releaseFeatureResults.addAll([older, newer])
      ..gitHistoryResult = GitHistoryResult(
        currentRef: mainRef,
        baseRef: releaseRef,
        items: <GitHistoryItem>[
          gitHistoryCommit(
            'm1',
            parents: <String>[],
            subject: 'Main Commit',
            references: const <GitHistoryItemRef>[mainRef],
          ),
          gitHistoryCommit(
            'f1',
            parents: <String>[],
            subject: 'Feature Commit',
            references: const <GitHistoryItemRef>[featureRef],
          ),
          gitHistoryCommit(
            'r1',
            parents: <String>[],
            subject: 'Release Commit',
            references: const <GitHistoryItemRef>[releaseRef],
          ),
        ],
        hasIncomingChanges: false,
        hasOutgoingChanges: false,
        hasMore: false,
        limit: 200,
      );
    final repository = GitHistoryFakeWorkbenchRepository()
      ..tabs.add(gitHistoryTab());
    await pumpGitHistorySurface(
      tester,
      backend: backend,
      repository: repository,
    );
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('git-history-merged-visibility-menu')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Hide Merged Names'));
    await tester.pumpAndSettle();
    expect(find.text('feature'), findsOneWidget);

    Future<void> selectTarget(String key) async {
      final target = find.byKey(
        const ValueKey<String>('git-history-merged-target-menu'),
      );
      await tester.ensureVisible(target);
      await tester.tap(target);
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(ValueKey<String>(key)));
      await tester.pumpAndSettle();
    }

    await selectTarget('git-history-merged-target-release');
    expect(backend.releaseFeatureResults, hasLength(1));
    await selectTarget('git-history-merged-target-current');
    await selectTarget('git-history-merged-target-release');
    expect(backend.releaseFeatureResults, isEmpty);

    newer.complete(false);
    await tester.pumpAndSettle();
    expect(find.text('feature'), findsOneWidget);
    expect(repository.tabs.single.gitHistoryMergedIntoRef, 'release');

    older.complete(true);
    await tester.pumpAndSettle();
    expect(find.text('feature'), findsOneWidget);
    expect(find.text('Feature Commit'), findsOneWidget);
    expect(repository.tabs.single.gitHistoryMergedIntoRef, 'release');

    await selectTarget('git-history-merged-target-current');
    final pendingTarget = Completer<GitHistoryResult>();
    backend.gitHistoryResultQueue.add(pendingTarget.future);
    await selectTarget('git-history-merged-target-release');
    expect(backend.gitHistoryResultQueue, isEmpty);
    final ancestorCallCount = backend.calls
        .where((call) => call.method == 'isAncestor')
        .length;

    await tester.tap(
      find.byKey(const ValueKey('git-history-merged-visibility-menu')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Show All'));
    await tester.pumpAndSettle();
    pendingTarget.complete(backend.gitHistoryResult);
    await tester.pumpAndSettle();

    expect(
      backend.calls.where((call) => call.method == 'isAncestor'),
      hasLength(ancestorCallCount),
    );
    expect(find.text('feature'), findsOneWidget);
    expect(
      repository.tabs.single.gitHistoryMergedBranchVisibility,
      WorkspaceGitHistoryMergedBranchVisibility.showAll,
    );
  });

  testWidgets('merged target changes comparison without checkout', (
    tester,
  ) async {
    const mainRef = GitHistoryItemRef(
      id: 'refs/heads/main',
      name: 'main',
      revision: 'm1',
      category: GitHistoryRefCategory.branches,
    );
    const releaseRef = GitHistoryItemRef(
      id: 'refs/heads/release',
      name: 'release',
      revision: 'r1',
      category: GitHistoryRefCategory.branches,
    );
    final backend = FakeGitBackend()
      ..sourceBranches = <String>['feature', 'main', 'release']
      ..headBranch = 'main'
      ..ancestorResults[('feature', 'release')] = true
      ..ancestorResults[('main', 'release')] = false
      ..gitHistoryResult = GitHistoryResult(
        currentRef: mainRef,
        baseRef: releaseRef,
        items: <GitHistoryItem>[
          gitHistoryCommit(
            'm1',
            parents: <String>[],
            subject: 'Main Commit',
            references: const <GitHistoryItemRef>[mainRef],
          ),
          gitHistoryCommit(
            'r1',
            parents: <String>[],
            subject: 'Release Commit',
            references: const <GitHistoryItemRef>[releaseRef],
          ),
        ],
        hasIncomingChanges: false,
        hasOutgoingChanges: false,
        hasMore: false,
        limit: 200,
      );
    final repository = GitHistoryFakeWorkbenchRepository()
      ..tabs.add(gitHistoryTab());

    await pumpGitHistorySurface(
      tester,
      backend: backend,
      repository: repository,
    );
    await tester.pumpAndSettle();

    expect(
      find.byKey(const ValueKey('git-history-merged-target-menu')),
      findsNothing,
    );
    await tester.tap(
      find.byKey(const ValueKey('git-history-merged-visibility-menu')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Hide Merged Names'));
    await tester.pumpAndSettle();
    final targetMenu = find.byKey(
      const ValueKey<String>('git-history-merged-target-menu'),
    );
    final rightActions = find.byKey(
      const ValueKey<String>('git-history-right-branch-actions'),
    );
    expect(
      find.descendant(of: rightActions, matching: targetMenu),
      findsOneWidget,
    );
    await tester.ensureVisible(targetMenu);
    await tester.tap(targetMenu);
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey<String>('git-history-merged-target-release')),
    );
    await tester.pumpAndSettle();

    expect(
      backend.calls.where(
        (call) =>
            call.method == 'isAncestor' &&
            call.args['ancestorRef'] == 'feature' &&
            call.args['descendantRef'] == 'release',
      ),
      hasLength(1),
    );
    expect(
      backend.calls.where((call) => call.method == 'switchBranch'),
      isEmpty,
    );
    expect(repository.tabs.single.gitHistoryMergedIntoRef, 'release');
    expect(
      repository.tabs.single.gitHistoryMergedBranchVisibility,
      WorkspaceGitHistoryMergedBranchVisibility.hideMergedNames,
    );
  });
  testWidgets('tapping a commit opens its diff tab', (tester) async {
    final backend = gitHistoryBackend(<GitHistoryItem>[
      gitHistoryCommit('abc123', parents: <String>[], subject: 'Only Commit'),
    ]);
    final repository = GitHistoryFakeWorkbenchRepository()
      ..tabs.add(gitHistoryTab());

    await pumpGitHistorySurface(
      tester,
      backend: backend,
      repository: repository,
    );
    await tester.pumpAndSettle();

    await tester.tap(find.text('Only Commit'));
    await tester.pumpAndSettle();

    expect(
      backend.calls.where((call) => call.method == 'commitCompare'),
      hasLength(1),
    );
    final diffTabs = repository.tabs
        .where((tab) => tab.kind == WorkspaceTabKind.gitDiff)
        .toList();
    expect(diffTabs, hasLength(1));
    expect(diffTabs.single.gitDiffScope, WorkspaceGitDiffScope.all);
    expect(diffTabs.single.gitDiffCommitOid, 'abc123');
    expect(diffTabs.single.gitDiffCommitSubject, 'Only Commit');
  });
  testWidgets('file history commit opens only that file diff', (tester) async {
    final backend =
        gitHistoryBackend(<GitHistoryItem>[
            gitHistoryCommit(
              'abc123',
              parents: <String>[],
              subject: 'File Change',
            ),
          ])
          ..gitCommitCompareResult = const GitCommitCompareResult(
            summary: GitCommitCompareSummary(
              commitOid: 'abc123',
              parentOid: 'def456',
              compareRef: 'abc123',
              baseRef: 'def456',
              changedFiles: 2,
              status: .ready,
            ),
            entries: <GitCommitChangeEntry>[
              GitCommitChangeEntry(
                path: 'lib/main.dart',
                oldPath: 'lib/old_main.dart',
                status: .renamed,
              ),
              GitCommitChangeEntry(path: 'lib/other.dart', status: .modified),
            ],
          );
    final tab = gitHistoryTab().copyWith(
      payload: <String, Object?>{
        workspaceTabGitHistoryFilePathPayloadKey: 'lib/main.dart',
      },
    );
    final repository = GitHistoryFakeWorkbenchRepository()..tabs.add(tab);

    await pumpGitHistorySurface(
      tester,
      backend: backend,
      repository: repository,
      tab: tab,
    );
    await tester.pumpAndSettle();

    await tester.tap(find.text('File Change'));
    await tester.pumpAndSettle();

    final diffTabs = repository.tabs
        .where((tab) => tab.kind == WorkspaceTabKind.gitDiff)
        .toList();
    expect(diffTabs, hasLength(1));
    expect(diffTabs.single.gitDiffScope, WorkspaceGitDiffScope.file);
    expect(diffTabs.single.filePath, 'lib/main.dart');
    expect(diffTabs.single.gitDiffOldPath, 'lib/old_main.dart');
  });
  testWidgets('modifier-clicking two file history commits compares the range', (
    tester,
  ) async {
    final backend =
        gitHistoryBackend(<GitHistoryItem>[
            gitHistoryCommit(
              'new123',
              parents: <String>['old123'],
              subject: 'New Version',
            ),
            gitHistoryCommit(
              'old123',
              parents: <String>['root123'],
              subject: 'Old Version',
            ),
          ])
          ..compareRangeResult = const GitCommitCompareResult(
            summary: GitCommitCompareSummary(
              commitOid: 'new123',
              parentOid: 'old123',
              compareRef: 'new123',
              baseRef: 'old123',
              changedFiles: 1,
              status: .ready,
            ),
            entries: <GitCommitChangeEntry>[
              GitCommitChangeEntry(path: 'lib/main.dart', status: .modified),
            ],
          );
    final tab = gitHistoryTab().copyWith(
      payload: <String, Object?>{
        workspaceTabGitHistoryFilePathPayloadKey: 'lib/main.dart',
      },
    );
    final repository = GitHistoryFakeWorkbenchRepository()..tabs.add(tab);

    await pumpGitHistorySurface(
      tester,
      backend: backend,
      repository: repository,
      tab: tab,
    );
    await tester.pumpAndSettle();

    final modifier = Platform.isMacOS
        ? LogicalKeyboardKey.metaLeft
        : LogicalKeyboardKey.controlLeft;
    await tester.sendKeyDownEvent(modifier);
    await tester.tap(find.text('Old Version'));
    await tester.pump();
    expect(
      backend.calls.where((call) => call.method == 'compareRange'),
      isEmpty,
    );

    await tester.tap(find.text('New Version'));
    await tester.pumpAndSettle();
    await tester.sendKeyUpEvent(modifier);

    final compareCall = backend.calls.singleWhere(
      (call) => call.method == 'compareRange',
    );
    expect(compareCall.args['baseRef'], 'old123');
    expect(compareCall.args['headRef'], 'new123');
    expect(
      backend.calls.where((call) => call.method == 'commitCompare'),
      isEmpty,
    );
    final diffTabs = repository.tabs
        .where((tab) => tab.kind == WorkspaceTabKind.gitDiff)
        .toList();
    expect(diffTabs, hasLength(1));
    expect(diffTabs.single.gitDiffScope, WorkspaceGitDiffScope.file);
    expect(diffTabs.single.filePath, 'lib/main.dart');
    expect(diffTabs.single.gitDiffCommitOid, 'new123');
    expect(diffTabs.single.gitDiffParentOid, 'old123');
  });
  testWidgets('secondary tapping a commit row copies its hash', (tester) async {
    String? copiedText;
    mockGitHistoryClipboard(tester, (text) => copiedText = text);
    final backend = gitHistoryBackend(<GitHistoryItem>[
      gitHistoryCommit('abc123', parents: <String>[], subject: 'Only Commit'),
    ]);
    final repository = GitHistoryFakeWorkbenchRepository()
      ..tabs.add(gitHistoryTab());

    await pumpGitHistorySurface(
      tester,
      backend: backend,
      repository: repository,
    );
    await tester.pumpAndSettle();

    await tester.tap(find.text('Only Commit'), buttons: kSecondaryMouseButton);
    await tester.pumpAndSettle();

    expect(find.text('Commit · abc123'), findsOneWidget);
    expect(find.text('Copy Commit Hash'), findsOneWidget);
    expect(find.text('Copy Commit Subject'), findsOneWidget);
    await tester.tap(find.text('Copy Commit Hash'));
    await tester.pump();

    expect(copiedText, 'abc123');
  });
  testWidgets('local branch badge switches through the workbench facade', (
    tester,
  ) async {
    final backend = gitHistoryBranchBackend();
    final controller = GitHistorySurfaceTestWorkbenchController(
      // The worktree-aware facade rejects a branch switch from a stale
      // workspace. This mounted graph belongs to the active workspace.
      WorkbenchState(
        projects: <Project>[gitHistoryProject()],
        activeWorkspaceId: 'workspace-1',
      ),
    );
    final toasts = captureAleraToasts();
    await pumpGitHistoryBranchSurface(
      tester,
      backend: backend,
      controller: controller,
    );

    await _switchBranchFromMenu(tester);

    expect(controller.switches, hasLength(1));
    expect(controller.switches.single.branch, 'feature');
    expect(
      backend.calls.where((call) => call.method == 'history'),
      hasLength(2),
    );
    expect(
      toasts,
      contains(
        isA<AleraToastData>().having(
          (toast) => toast.message,
          'message',
          'Switched to feature',
        ),
      ),
    );
    controller.failSwitchesWith(StateError('switch failed'));
    await _switchBranchFromMenu(tester);
    expect(toasts.last.tone, AleraToastTone.error);
    expect(toasts.last.message, contains('switch failed'));
  });
  testWidgets('remote and tag badges expose their ref actions', (tester) async {
    final backend = gitHistoryBackend(<GitHistoryItem>[
      gitHistoryCommit(
        'abc123',
        parents: <String>[],
        subject: 'Only Commit',
        references: const <GitHistoryItemRef>[
          GitHistoryItemRef(
            id: 'refs/remotes/origin/main',
            name: 'origin/main',
            category: GitHistoryRefCategory.remoteBranches,
          ),
          GitHistoryItemRef(
            id: 'refs/tags/v1.0.0',
            name: 'v1.0.0',
            category: GitHistoryRefCategory.tags,
          ),
        ],
      ),
    ]);
    final repository = GitHistoryFakeWorkbenchRepository()
      ..tabs.add(gitHistoryTab());

    await pumpGitHistorySurface(
      tester,
      backend: backend,
      repository: repository,
    );
    await tester.pumpAndSettle();

    await tester.tap(find.text('origin/main'), buttons: kSecondaryMouseButton);
    await tester.pumpAndSettle();
    expect(find.text('Branch · origin/main'), findsOneWidget);
    expect(find.text('Checkout Remote Branch'), findsOneWidget);
    expect(find.text('Delete Remote Branch'), findsOneWidget);
    expect(find.text('Pull into Current Branch'), findsOneWidget);
    expect(find.text('Copy Branch Name'), findsOneWidget);
    expect(find.text('Switch to Branch'), findsNothing);
    await tester.tapAt(const Offset(799, 399));
    await tester.pumpAndSettle();

    await tester.tap(find.text('v1.0.0'), buttons: kSecondaryMouseButton);
    await tester.pumpAndSettle();
    expect(find.text('Tag · v1.0.0'), findsOneWidget);
    expect(find.text('Push Tag'), findsOneWidget);
    expect(find.text('Delete Tag'), findsOneWidget);
    expect(find.text('Create Archive...'), findsOneWidget);
    expect(find.text('Copy Tag Name'), findsOneWidget);
    expect(find.text('Switch to Branch'), findsNothing);
  });
}

class _DeferredBranchDiscoveryBackend extends FakeGitBackend {
  final branchResults = <Completer<List<String>>>[];
  final headResults = <Completer<String>>[];

  @override
  Future<String> currentBranch(String path) async {
    final fallback = await super.currentBranch(path);
    if (headResults.isNotEmpty) return headResults.removeAt(0).future;
    return fallback;
  }

  @override
  Future<List<String>> listBranches(String path) async {
    final fallback = await super.listBranches(path);
    if (branchResults.isNotEmpty) return branchResults.removeAt(0).future;
    return fallback;
  }
}

class _DeferredMergedAncestorBackend extends FakeGitBackend {
  final releaseFeatureResults = <Completer<bool>>[];

  @override
  Future<bool> isAncestor({
    required String path,
    required String ancestorRef,
    required String descendantRef,
  }) async {
    final fallback = await super.isAncestor(
      path: path,
      ancestorRef: ancestorRef,
      descendantRef: descendantRef,
    );
    if (ancestorRef == 'feature' &&
        descendantRef == 'release' &&
        releaseFeatureResults.isNotEmpty) {
      return releaseFeatureResults.removeAt(0).future;
    }
    return fallback;
  }
}

Future<void> _switchBranchFromMenu(WidgetTester tester) async {
  await tester.tap(find.text('feature'), buttons: kSecondaryMouseButton);
  await tester.pumpAndSettle();
  expect(find.text('Branch · feature'), findsOneWidget);
  expect(find.text('Switch to Branch'), findsOneWidget);
  await tester.tap(find.text('Switch to Branch'));
  await tester.pumpAndSettle();
}
