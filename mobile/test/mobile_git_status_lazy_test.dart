import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_status_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

class _Host implements MobileRuntimeClient {
  int loads = 0;
  final stages = <(String, bool)>[];
  @override
  bool get supportsWorkspaceGitDiffArea => true;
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
    String workspaceId,
  ) async {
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

void main() {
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
      final rows = find.byWidgetPredicate(
        (w) => w is ListTile && w.key is ValueKey<(String, String)>,
      );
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
