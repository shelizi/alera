import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/workbench/presentation/delete_workspace_dialog.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_removal_error_text.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  final locales = <Locale, (String, String)>{
    const Locale('en'): (
      'The branch and its commits are kept.',
      'Worktree has uncommitted or untracked files (3).',
    ),
    const Locale('zh', 'TW'): ('分支與其中的提交會保留。', '有 3 個未提交或未追蹤的檔案'),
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
      expect(result, isTrue);

      final shown = workspaceRemovalErrorText(
        inside,
        StateError(
          'Worktree has uncommitted or untracked files (3). '
          'Commit or discard them, then remove it again.',
        ),
      );
      expect(shown, contains(unsaved));
      expect(workspaceRemovalErrorText(inside, 'other'), 'other');
    });
  }
}
