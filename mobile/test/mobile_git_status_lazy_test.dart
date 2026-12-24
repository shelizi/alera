import 'dart:async';

import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_status_rows.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_status_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

class _Host implements MobileRuntimeClient {
  int loads = 0;
  final stages = <(String, bool)>[];
  @override
  bool get supportsWorkspaceGitStatusPreview => false;
  @override
  bool get supportsWorkspaceGitDiffArea => true;
  @override
  bool get supportsWorkingTreeReadingDiff => false;
  @override
  bool get supportsWorkspaceGitPartialStage => false;
  @override
  bool get supportsWorkspaceGitHostedReview => false;
  @override
  bool get supportsWorkspaceGitStage => true;
  @override
  bool get supportsWorkspaceGitBatch => true;
  @override
  bool get supportsWorkspaceGitIntegrate => false;
  @override
  bool get supportsWorkspaceGitBranchManage => false;
  @override
  bool get supportsWorkspaceGitStash => false;
  @override
  bool get supportsWorkspaceGitSync => false;
  @override
  bool get supportsWorkspaceGitIgnore => false;
  @override
  bool get supportsWorkspaceGitDiscard => false;
  @override
  bool get supportsWorkspaceGitCommit => false;
  @override
  bool get supportsWorkspaceGitHistory => false;

  @override
  Future<MobileWorkspaceGitStatus> loadWorkspaceGitStatus(
    String workspaceId, {
    bool initial = false,
  }) async {
    expect(workspaceId, 'workspace');
    loads++;
    return MobileWorkspaceGitStatus(
      items: List.generate(
        200,
        (i) => MobileWorkspaceGitStatusEntry(
          relativePath: 'src/file${i.toString().padLeft(3, '0')}.dart',
          status: 'modified',
          staged: true,
          unstaged: true,
        ),
      ),
      truncated: false,
    );
  }

  @override
  Future<void> stageWorkspaceFile({
    required String workspaceId,
    required String relativePath,
    required bool stage,
  }) async {
    expect(workspaceId, 'workspace');
    stages.add((relativePath, stage));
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

class _PreviewHost extends _Host {
  final pending = Completer<MobileWorkspaceGitStatus>();
  Completer<MobileWorkspaceGitStatus>? pendingPreview;
  int previewLoads = 0;
  bool empty = false;
  bool failPreview = false;
  bool recent = false;

  @override
  bool get supportsWorkspaceGitStatusPreview => true;

  @override
  Future<MobileWorkspaceGitStatus> loadWorkspaceGitStatusPreview(
    String workspaceId,
  ) async {
    expect(workspaceId, 'workspace');
    previewLoads++;
    if (failPreview) throw StateError('Preview unavailable');
    if (pendingPreview != null) return pendingPreview!.future;
    return MobileWorkspaceGitStatus(
      items: [
        if (recent && !empty)
          MobileWorkspaceGitStatusEntry(
            relativePath: 'previous-untracked.txt',
            status: 'added',
            untracked: true,
            staged: false,
            unstaged: true,
          ),
        if (!empty)
          MobileWorkspaceGitStatusEntry(
            relativePath: 'staged.txt',
            status: 'modified',
            staged: true,
            unstaged: false,
          ),
      ],
      truncated: false,
      recentPreview: recent,
    );
  }

  @override
  Future<MobileWorkspaceGitStatus> loadWorkspaceGitStatus(
    String workspaceId, {
    bool initial = false,
  }) {
    expect(workspaceId, 'workspace');
    loads++;
    return pending.future;
  }
}

Future<void> _mountPreview(WidgetTester tester, _PreviewHost host) async {
  final catalog = FakeTerminalClient();
  addTearDown(catalog.dispose);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        hostConnectionControllerProvider.overrideWith2(
          (_) => _Connection(host),
        ),
        workspaceClientProvider('host').overrideWith((_) async => catalog),
      ],
      child: const MaterialApp(
        home: WorkspaceGitStatusScreen(
          hostId: 'host',
          workspaceId: 'workspace',
          workspaceName: 'Test',
        ),
      ),
    ),
  );
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 100));
}

class _LiveStatusHost extends _PreviewHost {
  final changes = StreamController<MobileRuntimeEvent>.broadcast();
  final pendingRefreshes = <Completer<MobileWorkspaceGitStatus>>[];
  @override
  Stream<MobileRuntimeEvent> get events => changes.stream;
  @override
  bool get supportsWorkspaceGitStatusPreview => false;

  @override
  Future<MobileWorkspaceGitStatus> loadWorkspaceGitStatus(
    String workspaceId, {
    bool initial = false,
  }) {
    loads++;
    final request = Completer<MobileWorkspaceGitStatus>();
    pendingRefreshes.add(request);
    return request.future;
  }

  void changed(String workspace) => changes.add(
    MobileRuntimeEvent('workspaceFilesChanged', {'workspaceId': workspace}),
  );
}

MobileWorkspaceGitStatus _changedStatus(String path) =>
    MobileWorkspaceGitStatus(
      items: [
        MobileWorkspaceGitStatusEntry(
          relativePath: path,
          status: 'modified',
          staged: true,
          unstaged: false,
        ),
      ],
      truncated: false,
    );

void main() {
  testWidgets('Git retries a failed scan on the next host event', (
    tester,
  ) async {
    final host = _LiveStatusHost();
    addTearDown(host.changes.close);
    await _mountPreview(tester, host);
    host.pendingRefreshes.single.complete(_changedStatus('old.dart'));
    await tester.pumpAndSettle();
    Future<void> change() async {
      host.changed('workspace');
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 120));
      await tester.pump();
    }

    await change();
    host.pendingRefreshes[1].completeError(
      StateError('Transient scan failure'),
    );
    await tester.pumpAndSettle();
    expect(host.loads, 2);
    expect(find.text('old.dart'), findsOneWidget);
    await change();
    expect(host.loads, 3);
    host.pendingRefreshes[2].complete(_changedStatus('new.dart'));
    await tester.pumpAndSettle();
    expect(find.text('new.dart'), findsOneWidget);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('Host events refresh Git status and keep old rows disabled', (
    tester,
  ) async {
    final host = _LiveStatusHost();
    addTearDown(host.changes.close);
    await _mountPreview(tester, host);
    host.pendingRefreshes.single.complete(_changedStatus('old.dart'));
    await tester.pumpAndSettle();
    expect(find.text('old.dart'), findsOneWidget);
    host.changed('other');
    await tester.pump(const Duration(seconds: 1));
    expect(host.loads, 1);
    for (var i = 0; i < 1000; i++) {
      host.changed('workspace');
    }
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 120));
    await tester.pump();
    expect(host.loads, 2);
    expect(find.text('old.dart'), findsOneWidget);
    expect(
      tester
          .widget<IconButton>(
            find.byKey(const ValueKey(('unstage', 'old.dart'))),
          )
          .onPressed,
      isNull,
    );
    host.changed('workspace');
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 120));
    expect(host.loads, 2);
    host.pendingRefreshes[1].complete(_changedStatus('middle.dart'));
    await tester.pump();
    await tester.pump();
    expect(host.loads, 3);
    host.pendingRefreshes[2].complete(_changedStatus('new.dart'));
    await tester.pumpAndSettle();
    expect(find.text('old.dart'), findsNothing);
    expect(find.text('middle.dart'), findsNothing);
    expect(find.text('new.dart'), findsOneWidget);
    expect(
      tester
          .widget<IconButton>(
            find.byKey(const ValueKey(('unstage', 'new.dart'))),
          )
          .onPressed,
      isNotNull,
    );
    await tester.pumpWidget(const SizedBox.shrink());
    host.changed('workspace');
    await tester.pump(const Duration(seconds: 1));
    expect(host.loads, 3);
  });

  testWidgets('slow preview cannot delay or overwrite the authoritative scan', (
    tester,
  ) async {
    final preview = Completer<MobileWorkspaceGitStatus>();
    final host = _PreviewHost()..pendingPreview = preview;
    await _mountPreview(tester, host);
    expect(host.previewLoads, 1);
    expect(host.loads, 1);
    expect(preview.isCompleted, isFalse);
    host.pending.complete(
      MobileWorkspaceGitStatus(items: [], truncated: false),
    );
    await tester.pumpAndSettle();
    expect(find.text('Working tree clean'), findsOneWidget);
    preview.complete(
      MobileWorkspaceGitStatus(
        items: [
          MobileWorkspaceGitStatusEntry(
            relativePath: 'late.txt',
            status: 'modified',
            staged: true,
            unstaged: false,
          ),
        ],
        truncated: false,
        recentPreview: true,
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('Working tree clean'), findsOneWidget);
    expect(find.text('late.txt'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'recent full preview displays both groups without enabling writes',
    (tester) async {
      final host = _PreviewHost()..recent = true;
      await _mountPreview(tester, host);
      expect(host.previewLoads, 1);
      expect(host.loads, 1);
      expect(find.text('Showing previous changes · Updating…'), findsOneWidget);
      expect(find.text('previous-untracked.txt'), findsOneWidget);
      expect(find.text('staged.txt'), findsOneWidget);
      expect(
        tester
            .widget<IconButton>(
              find.byKey(const ValueKey(('stage', 'previous-untracked.txt'))),
            )
            .onPressed,
        isNull,
      );
      expect(
        tester
            .widget<IconButton>(
              find.byKey(const ValueKey(('unstage', 'staged.txt'))),
            )
            .onPressed,
        isNull,
      );
      host.pending.complete(
        MobileWorkspaceGitStatus(items: [], truncated: false),
      );
      await tester.pumpAndSettle();
      expect(find.text('previous-untracked.txt'), findsNothing);
      expect(find.text('staged.txt'), findsNothing);
      expect(find.text('Working tree clean'), findsOneWidget);
      expect(host.stages, isEmpty);
    },
  );

  testWidgets('empty recent snapshot never claims a verified clean worktree', (
    tester,
  ) async {
    final host = _PreviewHost()
      ..recent = true
      ..empty = true;
    await _mountPreview(tester, host);
    expect(find.text('No changes in previous snapshot'), findsOneWidget);
    expect(find.text('Working tree clean'), findsNothing);
    host.pending.completeError(StateError('Full scan unavailable'));
    await tester.pumpAndSettle();
    expect(
      find.text('Previous changes · Refresh to enable actions.'),
      findsOneWidget,
    );
    expect(find.text('Working tree clean'), findsNothing);
  });

  testWidgets(
    'cold staged preview appears before full scan and disables writes',
    (tester) async {
      final host = _PreviewHost();
      await _mountPreview(tester, host);
      expect(host.previewLoads, 1);
      expect(host.loads, 1);
      expect(
        find.text('Staged preview · Scanning working tree…'),
        findsOneWidget,
      );
      expect(find.text('staged.txt'), findsOneWidget);
      expect(find.text('Working tree clean'), findsNothing);
      final action = find.byKey(const ValueKey(('unstage', 'staged.txt')));
      expect(tester.widget<IconButton>(action).onPressed, isNull);
      host.pending.complete(
        MobileWorkspaceGitStatus(
          items: [
            MobileWorkspaceGitStatusEntry(
              relativePath: 'staged.txt',
              status: 'modified',
              staged: true,
              unstaged: true,
            ),
          ],
          truncated: false,
        ),
      );
      await tester.pumpAndSettle();
      expect(
        find.text('Staged preview · Scanning working tree…'),
        findsNothing,
      );
      expect(tester.widget<IconButton>(action).onPressed, isNotNull);
      expect(find.byTooltip('Stage staged.txt'), findsOneWidget);
      expect(host.previewLoads, 1);
    },
  );

  testWidgets('empty index preview is not a clean worktree receipt', (
    tester,
  ) async {
    final host = _PreviewHost()..empty = true;
    await _mountPreview(tester, host);
    expect(find.text('No staged changes in preview'), findsOneWidget);
    expect(find.text('Working tree clean'), findsNothing);
    host.pending.complete(
      MobileWorkspaceGitStatus(items: [], truncated: false),
    );
    await tester.pumpAndSettle();
    expect(find.text('No staged changes in preview'), findsNothing);
    expect(find.text('Working tree clean'), findsOneWidget);
  });

  testWidgets('preview failure falls back to full status', (tester) async {
    final host = _PreviewHost()..failPreview = true;
    await _mountPreview(tester, host);
    expect(host.previewLoads, 1);
    expect(host.loads, 1);
    expect(find.text('Working tree clean'), findsNothing);
    host.pending.complete(
      MobileWorkspaceGitStatus(items: [], truncated: false),
    );
    await tester.pumpAndSettle();
    expect(find.text('Working tree clean'), findsOneWidget);
  });

  testWidgets('failed full scan leaves preview read only', (tester) async {
    final host = _PreviewHost();
    await _mountPreview(tester, host);
    host.pending.completeError(StateError('Full scan failed'));
    await tester.pumpAndSettle();
    expect(
      find.text(
        'Staged preview · Full scan failed. Refresh to enable actions.',
      ),
      findsOneWidget,
    );
    expect(
      tester
          .widget<IconButton>(
            find.byKey(const ValueKey(('unstage', 'staged.txt'))),
          )
          .onPressed,
      isNull,
    );
    expect(find.text('Working tree clean'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'large status builds only viewport rows and reaches exact staged and unstaged tail',
    (tester) async {
      final host = _Host();
      final catalog = FakeTerminalClient();
      addTearDown(catalog.dispose);
      tester.view.physicalSize = const Size(320, 740);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            hostConnectionControllerProvider.overrideWith2(
              (_) => _Connection(host),
            ),
            workspaceClientProvider('host').overrideWith((_) async => catalog),
          ],
          child: const MaterialApp(
            home: WorkspaceGitStatusScreen(
              hostId: 'host',
              workspaceId: 'workspace',
              workspaceName: 'Test',
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final list = find.byType(ListView);
      expect(list, findsOneWidget);
      final widget = tester.widget<ListView>(list);
      expect(widget.childrenDelegate, isA<SliverChildBuilderDelegate>());
      expect(
        widget.childrenDelegate.estimatedChildCount,
        greaterThanOrEqualTo(402),
      );
      final rows = find.byWidgetPredicate((w) => w is GitChangedFileTile);
      final initial = rows.evaluate().length;
      expect(initial, greaterThan(0));
      expect(initial, lessThan(30));
      expect(
        find.byKey(const ValueKey(('staged', 'src/file000.dart'))),
        findsOneWidget,
      );
      final tail = find.byKey(const ValueKey(('changes', 'src/file199.dart')));
      expect(tail, findsNothing);
      final scrollable = find
          .descendant(of: list, matching: find.byType(Scrollable))
          .first;
      final position = tester.state<ScrollableState>(scrollable).position;
      for (
        var attempts = 0;
        attempts < 12 && tail.evaluate().isEmpty;
        attempts++
      ) {
        position.jumpTo(position.maxScrollExtent);
        await tester.pumpAndSettle();
      }
      expect(tail, findsOneWidget);
      expect(rows.evaluate().length, lessThan(30));
      expect(
        find.byKey(const ValueKey(('staged', 'src/file000.dart'))),
        findsNothing,
      );
      final stage = find.descendant(
        of: tail,
        matching: find.byTooltip('Stage src/file199.dart'),
      );
      await tester.ensureVisible(stage);
      await tester.pumpAndSettle();
      await tester.tap(stage);
      await tester.pumpAndSettle();
      expect(find.text('Stage file changes?'), findsOneWidget);
      await tester.tap(find.widgetWithText(FilledButton, 'Stage'));
      await tester.pumpAndSettle();
      expect(host.stages, [('src/file199.dart', true)]);
      expect(host.loads, greaterThanOrEqualTo(2));
      expect(tester.takeException(), isNull);
      // The staged+unstaged fixture presents 400 logical file rows.
      // Report actual mounted row count, not an estimated rendering time.
      // ignore: avoid_print
      print('Git status: 400 logical file rows, $initial initially mounted');
    },
  );
}
