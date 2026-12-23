import 'package:alera/src/features/ai_assist/application/ai_assist_providers.dart';
import 'package:alera/src/features/ai_assist/application/ai_assist_service.dart';
import 'package:alera/src/features/ai_assist/domain/ai_assist_settings.dart';
import 'package:alera/src/features/settings/application/settings_controller.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_merge_resolution_dialog.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:alera/src/shared/infra/git/git_merge_conflict_models.dart';
import 'package:alera/src/shared/infra/git/git_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import '../unit/fake_git_backend.dart';

class _TestSettingsController(final AleraSettings _settings)
    extends SettingsController {
  @override
  AleraSettings build() => _settings;
}

class _StubAiAssistService implements AiAssistService {
  _StubAiAssistService(this._response);

  final String _response;

  @override
  void cancel(String workspacePath, AiAssistOperation operation) {}

  @override
  Future<AiAssistResult> generate(AiAssistRequest request) async {
    return AiAssistResult(text: _response, agentLabel: 'Test AI');
  }
}

Future<MergeResolutionOutcome?> _openDialog(
  WidgetTester tester, {
  required FakeGitBackend backend,
  AiAssistService? aiService,
  bool aiEnabled = false,
  String? sourceBranch = 'feature',
  String? targetBranch = 'main',
}) async {
  MergeResolutionOutcome? outcome;
  tester.view.physicalSize = const Size(1280, 900);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);

  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        gitBackendProvider.overrideWithValue(backend),
        settingsControllerProvider.overrideWith(
          () => _TestSettingsController(
            AleraSettings.defaults.copyWith(
              aiAssist: AiAssistSettings.defaults.copyWith(enabled: aiEnabled),
            ),
          ),
        ),
        if (aiService != null)
          aiAssistServiceProvider.overrideWithValue(aiService),
      ],
      child: MaterialApp(
        home: Scaffold(
          body: Builder(
            builder: (context) => TextButton(
              onPressed: () async {
                outcome = await showWorkspaceGitMergeResolutionDialog(
                  context,
                  path: '/repo',
                  sourceBranch: sourceBranch,
                  targetBranch: targetBranch,
                );
              },
              child: const Text('Open Resolver'),
            ),
          ),
        ),
      ),
    ),
  );
  await tester.tap(find.text('Open Resolver'));
  await tester.pumpAndSettle();
  return outcome;
}

void main() {
  testWidgets(
    'resolves conflict hunks, advances to completion screen, and commits merge',
    (tester) async {
      final backend = FakeGitBackend()
        ..mergeInProgressResult = true
        ..mergeConflictedPathsResult = <String>['lib/app.dart']
        ..gitRepositoryStateResult = const GitRepositoryState(
          branch: 'main',
          hasConflicts: true,
          mergeInProgress: true,
          mergeMessage: "Merge branch 'feature' into main",
        )
        ..mergeConflictPreviews['lib/app.dart'] = const GitMergeConflictPreview(
          base: 'line\n',
          ours: 'main\n',
          theirs: 'feature\n',
          worktree:
              'start\n<<<<<<< HEAD\nmain\n=======\nfeature\n>>>>>>> feature\nend\n',
        );

      MergeResolutionOutcome? outcome;
      tester.view.physicalSize = const Size(1280, 900);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);

      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            gitBackendProvider.overrideWithValue(backend),
            settingsControllerProvider.overrideWith(
              () => _TestSettingsController(
                AleraSettings.defaults.copyWith(
                  aiAssist: AiAssistSettings.defaults.copyWith(enabled: false),
                ),
              ),
            ),
          ],
          child: MaterialApp(
            home: Scaffold(
              body: Builder(
                builder: (context) => TextButton(
                  onPressed: () async {
                    outcome = await showWorkspaceGitMergeResolutionDialog(
                      context,
                      path: '/repo',
                      sourceBranch: 'feature',
                      targetBranch: 'main',
                    );
                  },
                  child: const Text('Open Resolver'),
                ),
              ),
            ),
          ),
        ),
      );

      await tester.tap(find.text('Open Resolver'));
      await tester.pumpAndSettle();

      expect(find.text('Resolve Merge Conflicts'), findsOneWidget);
      expect(find.text('feature -> main'), findsOneWidget);
      expect(find.text('1 Unresolved'), findsOneWidget);
      expect(find.text('0 / 1 Resolved'), findsOneWidget);

      final applyButton = find.byKey(
        const ValueKey<String>('merge-apply-hunks-button'),
      );
      expect(tester.widget<FilledButton>(applyButton).onPressed, isNull);

      await tester.tap(find.byKey(const ValueKey<String>('merge-hunk-0-both')));
      await tester.pumpAndSettle();
      expect(find.text('1 / 1 Resolved'), findsOneWidget);
      expect(tester.widget<FilledButton>(applyButton).onPressed, isNotNull);

      await tester.tap(applyButton);
      await tester.pumpAndSettle();

      expect(
        backend.calls
            .where((call) => call.method == 'resolveMergeConflictContent')
            .single
            .args,
        <String, Object?>{
          'path': '/repo',
          'filePath': 'lib/app.dart',
          'content': 'start\nmain\nfeature\nend\n',
        },
      );

      expect(find.text('All Conflicts Resolved'), findsAtLeastNWidgets(1));
      expect(
        tester
            .widget<TextField>(
              find.byKey(const ValueKey<String>('merge-commit-message-field')),
            )
            .controller
            ?.text,
        "Merge branch 'feature' into main",
      );

      await tester.tap(
        find.byKey(const ValueKey<String>('merge-complete-button')),
      );
      await tester.pumpAndSettle();

      expect(
        backend.calls.where((call) => call.method == 'commit').single.args,
        <String, Object?>{
          'path': '/repo',
          'message': "Merge branch 'feature' into main",
        },
      );
      expect(outcome, MergeResolutionOutcome.completed);
    },
  );

  testWidgets('manual edit blocks saving while conflict markers remain', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..mergeInProgressResult = true
      ..mergeConflictedPathsResult = <String>['README.md']
      ..mergeConflictPreviews['README.md'] = const GitMergeConflictPreview(
        base: 'base\n',
        ours: 'ours\n',
        theirs: 'theirs\n',
        worktree: '<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> feature\n',
      );

    await _openDialog(tester, backend: backend);

    await tester.tap(find.text('Manual Edit'));
    await tester.pumpAndSettle();

    final saveButton = find.byKey(
      const ValueKey<String>('merge-save-manual-button'),
    );
    expect(tester.widget<FilledButton>(saveButton).onPressed, isNull);
    expect(
      find.text('Conflict markers are still present in the editor.'),
      findsOneWidget,
    );

    await tester.enterText(
      find.byKey(const ValueKey<String>('merge-manual-editor')),
      'clean merged output\n',
    );
    await tester.pumpAndSettle();
    expect(tester.widget<FilledButton>(saveButton).onPressed, isNotNull);

    await tester.tap(saveButton);
    await tester.pumpAndSettle();
    expect(
      backend.calls
          .where((call) => call.method == 'resolveMergeConflictContent')
          .single
          .args['content'],
      'clean merged output\n',
    );
  });

  testWidgets('delete/modify conflict offers delete and keep actions', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..mergeInProgressResult = true
      ..mergeConflictedPathsResult = <String>['removed.txt']
      ..mergeConflictPreviews['removed.txt'] = const GitMergeConflictPreview(
        base: 'old\n',
        ours: null,
        theirs: 'updated\n',
        worktree: 'updated\n',
      );

    await _openDialog(tester, backend: backend);

    expect(find.text('Delete/Modify'), findsOneWidget);
    expect(find.text('Delete File'), findsOneWidget);
    expect(find.text('Keep Incoming'), findsOneWidget);

    await tester.tap(find.text('Keep Incoming'));
    await tester.pumpAndSettle();

    expect(
      backend.calls
          .where((call) => call.method == 'resolveMergeConflict')
          .single
          .args,
      <String, Object?>{
        'path': '/repo',
        'filePath': 'removed.txt',
        'ours': false,
      },
    );
  });

  testWidgets('AI suggestion loads into manual edit without modifying index', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..mergeInProgressResult = true
      ..mergeConflictedPathsResult = <String>['lib/service.dart']
      ..mergeConflictPreviews['lib/service.dart'] =
          const GitMergeConflictPreview(
            base: 'base\n',
            ours: 'ours\n',
            theirs: 'theirs\n',
            worktree:
                '<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> feature\n',
          );

    await _openDialog(
      tester,
      backend: backend,
      aiEnabled: true,
      aiService: _StubAiAssistService(
        '{"merged":"ours\\ntheirs\\n","explanation":"Combined both lines."}',
      ),
    );

    await tester.tap(find.text('Suggest Merge with AI'));
    await tester.pumpAndSettle();
    expect(find.text('AI suggestion ready for review.'), findsOneWidget);
    expect(
      backend.calls.where(
        (call) => call.method.startsWith('resolveMergeConflict'),
      ),
      isEmpty,
    );

    await tester.tap(find.text('Apply to Editor'));
    await tester.pumpAndSettle();
    expect(
      tester
          .widget<TextField>(
            find.byKey(const ValueKey<String>('merge-manual-editor')),
          )
          .controller
          ?.text,
      'ours\ntheirs\n',
    );
    expect(
      backend.calls.where(
        (call) => call.method.startsWith('resolveMergeConflict'),
      ),
      isEmpty,
    );
  });

  testWidgets('binary conflict allows accepting a side and disables AI', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..mergeInProgressResult = true
      ..mergeConflictedPathsResult = <String>['assets/logo.png']
      ..mergeConflictPreviews['assets/logo.png'] =
          const GitMergeConflictPreview(isBinary: true);

    await _openDialog(tester, backend: backend, aiEnabled: true);

    expect(find.text('Binary'), findsOneWidget);
    expect(
      find.text(
        'Binary conflict file. Accept Current or Accept Incoming to resolve, or resolve externally.',
      ),
      findsOneWidget,
    );
    expect(find.text('Suggest Merge with AI'), findsNothing);

    await tester.tap(find.text('Accept Current'));
    await tester.pumpAndSettle();

    expect(
      backend.calls
          .where((call) => call.method == 'resolveMergeConflict')
          .single
          .args,
      <String, Object?>{
        'path': '/repo',
        'filePath': 'assets/logo.png',
        'ours': true,
      },
    );
  });

  testWidgets('abort merge confirms and aborts in-progress merge', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..mergeInProgressResult = true
      ..mergeConflictedPathsResult = <String>['lib/a.dart']
      ..mergeConflictPreviews['lib/a.dart'] = const GitMergeConflictPreview(
        base: 'base\n',
        ours: 'ours\n',
        theirs: 'theirs\n',
        worktree: '<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> feature\n',
      );

    await _openDialog(tester, backend: backend);

    await tester.tap(find.text('Abort Merge'));
    await tester.pumpAndSettle();
    expect(find.text('Abort Merge?'), findsOneWidget);

    await tester.tap(find.text('Abort Merge').last);
    await tester.pumpAndSettle();

    expect(
      backend.calls.where((call) => call.method == 'abortMergeInProgress'),
      hasLength(1),
    );
  });
}
