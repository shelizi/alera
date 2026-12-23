import 'package:alera/src/features/external_editor/application/external_editor_providers.dart';
import 'package:alera/src/features/external_editor/domain/external_editor_spec.dart';
import 'package:alera/src/features/settings/application/settings_controller.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/features/workbench/application/source_control_watcher.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_source_control_scope.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_diff_panel.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:alera/src/shared/infra/git/git_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import '../unit/fake_git_backend.dart';
import '../unit/fake_source_control_watcher.dart';

class _MergeBannerSettingsController(final AleraSettings _settings)
    extends SettingsController {
  @override
  AleraSettings build() => _settings;
}

Workspace _workspace() {
  final now = DateTime.utc(2026, 12, 23);
  return Workspace(
    id: 'ws-1',
    projectId: 'proj-1',
    name: 'Main',
    path: '/repo',
    branch: 'main',
    kind: .main,
    status: .active,
    createdAt: now,
    updatedAt: now,
  );
}

Future<void> _pumpMergePanel(
  WidgetTester tester, {
  required FakeGitBackend backend,
}) async {
  final workspace = _workspace();
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        gitBackendProvider.overrideWithValue(backend),
        sourceControlWatcherProvider.overrideWithValue(
          FakeSourceControlWatcher(),
        ),
        settingsControllerProvider.overrideWith(
          () => _MergeBannerSettingsController(AleraSettings.defaults),
        ),
        installedExternalEditorsProvider.overrideWith(
          (ref) async => const <ExternalEditorSpec>[],
        ),
        resolvedExternalEditorProvider.overrideWith((ref) async => null),
      ],
      child: MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 360,
            height: 600,
            child: WorkspaceGitDiffPanel(
              workspace: workspace,
              sourceControlScope: WorkspaceSourceControlScope(
                workspaceId: workspace.id,
                workspacePath: workspace.path,
                path: workspace.path,
              ),
              viewMode: .flat,
              onViewModeChanged: (_) {},
              groupMode: .byArea,
              onGroupModeChanged: (_) {},
              onOpenGitDiff: ({
                area,
                relativePath,
                gitDiffRoot,
                required scope,
                bool preview = false,
              }) async {},
              onOpenGitCommitDiff: ({
                relativePath,
                oldPath,
                required scope,
                gitDiffRoot,
                required commitOid,
                parentOid,
                required compareRef,
                subject,
                message,
                bool preview = false,
              }) async {},
            ),
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  testWidgets(
    'shows merge banner with resolve and abort actions during conflicts',
    (tester) async {
      final backend = FakeGitBackend()
        ..gitRepositoryStateResult = const GitRepositoryState(
          branch: 'main',
          hasConflicts: true,
          mergeInProgress: true,
          mergeMessage: "Merge branch 'feature' into main",
        );

      await _pumpMergePanel(tester, backend: backend);

      expect(
        find.byKey(const ValueKey<String>('source-control-merge-banner')),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey<String>('source-control-resolve-conflicts')),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey<String>('source-control-abort-merge')),
        findsOneWidget,
      );
      expect(
        tester
            .widget<TextField>(
              find.byKey(const ValueKey<String>('source-control-message-field')),
            )
            .controller
            ?.text,
        "Merge branch 'feature' into main",
      );
    },
  );

  testWidgets(
    'prefills merge message and completes merge once conflicts are resolved',
    (tester) async {
      final backend = FakeGitBackend()
        ..gitRepositoryStateResult = const GitRepositoryState(
          branch: 'main',
          hasConflicts: false,
          mergeInProgress: true,
          mergeMessage: "Merge branch 'feature' into main",
        );

      await _pumpMergePanel(tester, backend: backend);

      expect(
        find.byKey(const ValueKey<String>('source-control-complete-merge')),
        findsOneWidget,
      );
      await tester.tap(
        find.byKey(const ValueKey<String>('source-control-complete-merge')),
      );
      await tester.pumpAndSettle();

      expect(
        backend.calls.where((call) => call.method == 'commit').single.args,
        <String, Object?>{
          'path': '/repo',
          'message': "Merge branch 'feature' into main",
        },
      );
    },
  );
}
