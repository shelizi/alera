import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_branch_removal.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:alera_mobile/src/features/workbench/presentation/delete_workspace_dialog.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_actions_sheet.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_removal_error_text.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

void main() {
  final locales = <Locale, (String, String)>{
    const Locale('en'): (
      'The branch and its commits are kept.',
      'Worktree has uncommitted or untracked files (3).',
    ),
    const Locale('zh', 'TW'): ('分支與其中的 Commit 會保留。', '有 3 個未提交或未追蹤的檔案'),
    const Locale('zh', 'CN'): ('分支与其中的提交会保留。', '有 3 个未提交或未跟踪的文件'),
    const Locale('ja'): ('ブランチとそのコミットは残ります。', '未追跡のファイルが 3 個あります'),
  };

  for (final MapEntry(key: locale, value: (kept, unsaved)) in locales.entries) {
    testWidgets('deleting keeps the branch and explains refusals in $locale', (
      tester,
    ) async {
      bool? result;
      late BuildContext inside;
      await tester.pumpWidget(
        MaterialApp(
          locale: locale,
          supportedLocales: locales.keys,
          localizationsDelegates: GlobalMaterialLocalizations.delegates,
          home: Builder(
            builder: (context) {
              inside = context;
              return TextButton(
                onPressed: () async => result = await showDeleteWorkspaceDialog(
                  context,
                  // Alera created this branch, which older versions deleted.
                  workspace: const WorkspaceSummary(
                    id: 'workspace-1',
                    projectId: 'project-1',
                    name: 'Alera',
                    path: '/repo/alera',
                    branch: 'feature/x',
                  ),
                  cascadeCount: 1,
                ),
                child: const Text('Open'),
              );
            },
          ),
        ),
      );
      await tester.tap(find.text('Open'));
      await tester.pumpAndSettle();
      expect(find.textContaining(kept), findsOneWidget);
      await tester.tap(find.byType(FilledButton));
      await tester.pumpAndSettle();
      // The branch is only deleted when the user ticks the choice.
      expect(result, isFalse);

      final shown = workspaceRemovalErrorText(
        inside,
        StateError(
          'Worktree has uncommitted or untracked files (3). '
          'Commit or discard them, then remove it again.',
        ),
      );
      expect(shown, contains(unsaved));
      expect(workspaceRemovalErrorText(inside, 'other'), 'other');
      const used =
          'Branch "feat/x" is also used by another worktree (C:/a (2)). '
          'Keep it, then remove the worktree again.';
      final refused = workspaceRemovalErrorText(inside, used);
      expect(refused, allOf(contains('feat/x'), contains('C:/a (2)')));
      expect(refused == used, locale == const Locale('en'));
    });
  }

  Future<_BranchClient> openSheet(
    WidgetTester tester, {
    bool supported = true,
    bool asks = true,
  }) async {
    tester.view.physicalSize = const Size(1200, 4000);
    addTearDown(tester.view.reset);
    final client = _BranchClient(supported);
    addTearDown(client.dispose);
    late WorkspaceListData data;
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          workspaceClientProvider('host').overrideWith((ref) async => client),
        ],
        child: MaterialApp(
          home: Scaffold(
            body: Consumer(
              builder: (context, ref, _) {
                final list = ref.watch(workspaceListControllerProvider('host'));
                if (list.value case final value?) data = value;
                return TextButton(
                  onPressed: () => showWorkspaceActionsSheet(
                    context,
                    ref,
                    hostId: 'host',
                    workspace: _feature,
                    data: WorkspaceListData(
                      supportsMutations: true,
                      supportsBranchRemoval: data.supportsBranchRemoval,
                      confirmWorkspaceRemoval: asks,
                      projects: data.projects,
                      workspaces: data.workspaces,
                      tags: data.tags,
                      activity: data.activity,
                      agentPresence: data.agentPresence,
                    ),
                  ),
                  child: const Text('Open'),
                );
              },
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    return client;
  }

  Future<void> chooseRemove(WidgetTester tester) async {
    await tester.tap(find.text('Open'));
    await tester.pumpAndSettle();
    final entry = find.byIcon(AleraIcons.delete);
    await tester.ensureVisible(entry);
    await tester.tap(entry);
    await tester.pumpAndSettle();
  }

  testWidgets('an unmerged branch is only deleted after a second question', (
    tester,
  ) async {
    final client = await openSheet(tester);
    Future<void> tickAndRemove() async {
      await chooseRemove(tester);
      await tester.tap(find.text('Also Delete Local Branch'));
      await tester.pumpAndSettle();
      await tester.tap(find.byType(FilledButton));
      await tester.pumpAndSettle();
      expect(find.text('Delete Unmerged Branch?'), findsOneWidget);
      expect(find.textContaining('"feature/x"'), findsOneWidget);
      expect(find.textContaining('pushed: 2.'), findsOneWidget);
    }

    await tickAndRemove();
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(client.removals, <String?>[null]);

    await tickAndRemove();
    await tester.tap(find.byType(FilledButton));
    await tester.pumpAndSettle();
    expect(client.removals, <String?>[null, null, 'a1']);
    expect(client.calls.where((call) => call.startsWith('removeW')), isEmpty);
  });

  testWidgets('an older runtime is not asked to delete a branch', (
    tester,
  ) async {
    final client = await openSheet(tester, supported: false);
    await chooseRemove(tester);
    expect(find.text('Also Delete Local Branch'), findsNothing);
    await tester.tap(find.byType(FilledButton));
    await tester.pumpAndSettle();
    expect(client.removals, isEmpty);
    expect(client.calls, contains('removeWorkspace workspace-1 false'));
  });

  testWidgets('without the question the branch always stays', (tester) async {
    final client = await openSheet(tester, asks: false);
    await chooseRemove(tester);
    expect(client.removals, isEmpty);
    expect(client.calls, contains('removeWorkspace workspace-1 false'));
  });
}

const _feature = WorkspaceSummary(
  id: 'workspace-1',
  projectId: 'project-1',
  name: 'Alera',
  path: '/repo/alera',
  branch: 'feature/x',
);

class _BranchClient(@override final bool supportsBranchRemoval)
    extends FakeTerminalClient
    implements MobileWorkspaceBranchRemovalClient {
  final List<String?> removals = <String?>[];

  @override
  Future<void> removeManagedWorkspaceAndBranch(
    String workspaceId,
    WorkspaceBranchRemoval branchRemoval,
  ) async {
    removals.add(branchRemoval.confirmedUnmergedTip);
    if (branchRemoval.confirmedUnmergedTip != 'a1') {
      throw const WorkspaceBranchNotMergedException(
        branch: 'feature/x',
        tip: 'a1',
        commits: 2,
      );
    }
  }
}
