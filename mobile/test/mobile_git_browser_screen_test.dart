import 'dart:async';

import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_compare_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_history_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_revision_patch_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

const _base = '1111111111111111111111111111111111111111';
const _target = '2222222222222222222222222222222222222222';
const _files = [
  MobileWorkspaceGitChangedFile(relativePath: 'src/a.dart', status: 'modified'),
  MobileWorkspaceGitChangedFile(relativePath: 'src/b.dart', status: 'modified'),
  MobileWorkspaceGitChangedFile(
    relativePath: 'src/c.dart',
    oldPath: 'src/old.dart',
    status: 'renamed',
  ),
];

class _GitClient implements MobileRuntimeClient {
  final historyLimits = <int>[];
  final patchRequests = <(String, String?, String, String)>[];
  final pending = <String, Completer<MobileWorkspaceGitRevisionPatch>>{};
  bool deferPatches = false;
  int compareCalls = 0;

  @override
  bool get supportsWorkspaceGitCompare => true;

  @override
  Future<MobileWorkspaceGitHistory> loadWorkspaceGitHistory(
    String workspaceId, {
    int limit = 60,
  }) async {
    historyLimits.add(limit);
    return const MobileWorkspaceGitHistory(
      branch: 'main',
      commits: [
        MobileWorkspaceGitCommit(
          id: _target,
          summary: 'Improve runtime',
          message: '修復終端機',
          author: 'Alice',
          timestamp: 10,
          parents: [_base],
        ),
        MobileWorkspaceGitCommit(
          id: _base,
          summary: 'Update graph',
          message: 'branch graph',
          author: 'Bob',
          timestamp: 1,
          parents: [],
        ),
      ],
    );
  }

  @override
  Future<MobileWorkspaceGitComparison> compareWorkspaceGitCommits({
    required String workspaceId,
    String? baseCommit,
    required String targetCommit,
  }) async {
    compareCalls++;
    return MobileWorkspaceGitComparison(
      baseCommit: baseCommit,
      targetCommit: targetCommit,
      items: _files,
      truncated: true,
    );
  }

  MobileWorkspaceGitRevisionPatch patch(String path) =>
      MobileWorkspaceGitRevisionPatch(
        baseCommit: _base,
        targetCommit: _target,
        relativePath: path,
        patch: '@@ -1 +1 @@\n-old\n+patch for $path\n',
        truncated: false,
      );

  @override
  Future<MobileWorkspaceGitRevisionPatch> loadWorkspaceGitRevisionPatch({
    required String workspaceId,
    String? baseCommit,
    required String targetCommit,
    required String relativePath,
  }) async {
    patchRequests.add((workspaceId, baseCommit, targetCommit, relativePath));
    if (!deferPatches) return patch(relativePath);
    return (pending[relativePath] =
            Completer<MobileWorkspaceGitRevisionPatch>())
        .future;
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _Connection extends HostConnectionController {
  _Connection(this.client);
  final MobileRuntimeClient client;
  @override
  Future<MobileRuntimeClient> build(String hostId) async => client;
}

Future<void> _mount(
  WidgetTester tester,
  _GitClient client,
  Widget screen,
) async {
  tester.view.physicalSize = const Size(390, 844);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        hostConnectionControllerProvider.overrideWith2(
          (_) => _Connection(client),
        ),
      ],
      child: MaterialApp(home: screen),
    ),
  );
  await tester.pump();
  await tester.pump();
}

void main() {
  testWidgets(
    'history search is local and keeps loaded commit scope explicit',
    (tester) async {
      final client = _GitClient();
      await _mount(
        tester,
        client,
        const WorkspaceGitHistoryScreen(
          hostId: 'host',
          workspaceId: 'ws',
          workspaceName: 'Main',
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('Improve runtime'), findsOneWidget);
      expect(find.text('Update graph'), findsOneWidget);
      await tester.enterText(find.byType(TextField), 'alice 修復');
      await tester.pumpAndSettle();
      expect(find.text('Improve runtime'), findsOneWidget);
      expect(find.text('Update graph'), findsNothing);
      expect(find.text('1 / 2 loaded commits'), findsOneWidget);
      expect(client.historyLimits, [60]);
    },
  );

  testWidgets('changed files filter and switch within one exact comparison', (
    tester,
  ) async {
    final client = _GitClient();
    await _mount(
      tester,
      client,
      const WorkspaceGitCompareScreen(
        hostId: 'host',
        workspaceId: 'ws',
        baseCommit: _base,
        targetCommit: _target,
      ),
    );
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'a.dart');
    await tester.pumpAndSettle();
    expect(find.text('1 / 3 loaded files'), findsOneWidget);
    expect(find.text('src/b.dart'), findsNothing);
    await tester.tap(find.text('src/a.dart'));
    await tester.pumpAndSettle();
    expect(find.text('Diff: a.dart'), findsOneWidget);
    await tester.tap(find.byTooltip('Next changed file'));
    await tester.pumpAndSettle();
    expect(find.text('Diff: b.dart'), findsOneWidget);
    await tester.tap(find.text('src/b.dart'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).last, 'old.dart');
    await tester.pumpAndSettle();
    await tester.tap(find.text('src/c.dart'));
    await tester.pumpAndSettle();
    expect(find.text('Diff: c.dart'), findsOneWidget);
    expect(find.text('From src/old.dart'), findsOneWidget);
    expect(find.text('3/3+ files'), findsOneWidget);
    expect(client.compareCalls, 1);
    expect(client.patchRequests, [
      ('ws', _base, _target, 'src/a.dart'),
      ('ws', _base, _target, 'src/b.dart'),
      ('ws', _base, _target, 'src/c.dart'),
    ]);
    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(find.text('Changed files'), findsOneWidget);
  });

  testWidgets(
    'late and mismatched responses never appear under another file title',
    (tester) async {
      final client = _GitClient()..deferPatches = true;
      await _mount(
        tester,
        client,
        const WorkspaceGitRevisionPatchScreen(
          hostId: 'host',
          workspaceId: 'ws',
          baseCommit: _base,
          targetCommit: _target,
          relativePath: 'src/a.dart',
          changedFiles: _files,
        ),
      );
      client.pending['src/a.dart']!.complete(client.patch('src/a.dart'));
      await tester.pumpAndSettle();
      expect(
        find.textContaining('patch for src/a.dart', findRichText: true),
        findsOneWidget,
      );
      await tester.tap(find.byTooltip('Next changed file'));
      await tester.pump();
      expect(
        find.textContaining('patch for src/a.dart', findRichText: true),
        findsNothing,
      );
      await tester.tap(find.byTooltip('Next changed file'));
      await tester.pump();
      client.pending['src/c.dart']!.complete(client.patch('src/c.dart'));
      await tester.pumpAndSettle();
      client.pending['src/b.dart']!.complete(client.patch('src/b.dart'));
      await tester.pumpAndSettle();
      expect(
        find.textContaining('patch for src/c.dart', findRichText: true),
        findsOneWidget,
      );
      expect(
        find.textContaining('patch for src/b.dart', findRichText: true),
        findsNothing,
      );
      await tester.tap(find.byTooltip('Previous changed file'));
      await tester.pump();
      client.pending['src/b.dart']!.complete(client.patch('src/a.dart'));
      await tester.pumpAndSettle();
      expect(find.textContaining('Git patch does not match'), findsOneWidget);
      expect(
        find.textContaining('patch for src/a.dart', findRichText: true),
        findsNothing,
      );
    },
  );
}
