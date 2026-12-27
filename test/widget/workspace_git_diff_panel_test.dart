import 'dart:async';

import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/features/external_editor/application/external_editor_providers.dart';
import 'package:alera/src/features/external_editor/domain/external_editor_launch_result.dart';
import 'package:alera/src/features/external_editor/domain/external_editor_launcher.dart';
import 'package:alera/src/features/external_editor/domain/external_editor_spec.dart';
import 'package:alera/src/features/ai_assist/application/ai_assist_providers.dart';
import 'package:alera/src/features/ai_assist/application/ai_assist_service.dart';
import 'package:alera/src/features/ai_assist/domain/ai_assist_settings.dart';
import 'package:alera/src/features/projects/application/project_providers.dart';
import 'package:alera/src/features/settings/application/settings_controller.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/features/workbench/application/source_control_watcher.dart';
import 'package:alera/src/features/workbench/application/workspace_folder_opener.dart';
import 'package:alera/src/features/workbench/application/workspace_source_control_controller.dart';
import 'package:alera/src/features/workbench/domain/workbench_view_prefs.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_source_control_scope.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_diff_panel.dart';
import 'package:alera/src/features/workbench/presentation/terminal_path_drop.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:alera/src/shared/infra/git/git_exception.dart';
import 'package:alera/src/shared/infra/git/git_providers.dart';
import 'package:alera/src/shared/infra/process/process_runner.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

import '../unit/fake_git_backend.dart';
import '../unit/fake_source_control_watcher.dart';

part 'workspace_git_diff_panel_preview_test_cases.dart';
part 'workspace_git_diff_panel_context_menu_test_cases.dart';
part 'workspace_git_diff_panel_toolbar_test_cases.dart';

void main() {
  _registerWorkspaceGitDiffPanelPreviewTests();
  _registerWorkspaceGitDiffPanelContextMenuTests();
  _registerWorkspaceGitDiffPanelToolbarTests();
  testWidgets('git diff panel hides zero-valued line counts', (tester) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/new.dart',
            area: .untracked,
            status: .untracked,
            added: 12,
            removed: 0,
          ),
        ],
      );

    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          gitBackendProvider.overrideWithValue(backend),
          sourceControlWatcherProvider.overrideWithValue(
            FakeSourceControlWatcher(),
          ),
          settingsControllerProvider.overrideWith(
            () => _PanelSettingsController(.defaults),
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
              height: 420,
              child: WorkspaceGitDiffPanel(
                workspace: _workspace(),
                sourceControlScope: _sourceControlScope(),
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

    expect(find.text('+12'), findsOneWidget);
    expect(find.text('-0'), findsNothing);
  });

  testWidgets(
    'Open Changes in Zed bulk-opens unique live files and excludes deleted and submodule roots',
    (tester) async {
      final backend = FakeGitBackend()
        ..gitStatusResult = const GitStatusResult(
          entries: <GitChangeEntry>[
            GitChangeEntry(
              path: 'lib/one.dart',
              area: .unstaged,
              status: .modified,
            ),
            GitChangeEntry(
              path: 'lib/one.dart',
              area: .staged,
              status: .modified,
            ),
            GitChangeEntry(
              path: 'lib/deleted.dart',
              area: .unstaged,
              status: .deleted,
            ),
            GitChangeEntry(
              path: 'vendor/pkg',
              area: .unstaged,
              status: .modified,
              submodule: GitSubmoduleStatus(
                commitChanged: true,
                trackedChanges: false,
                untrackedChanges: false,
                inspectable: true,
              ),
            ),
            GitChangeEntry(
              path: 'lib/two.dart',
              area: .untracked,
              status: .untracked,
            ),
          ],
        );
      final launcher = _RecordingExternalEditorLauncher();

      await _pumpPanel(
        tester,
        backend: backend,
        externalEditorLauncher: launcher,
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Source Control Actions'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Open Changes in Zed'));
      await tester.pumpAndSettle();

      expect(launcher.fileGroups, hasLength(1));
      expect(launcher.fileGroups.single.filePaths, hasLength(2));
      expect(
        launcher.fileGroups.single.filePaths[0],
        endsWith(p.join('lib', 'one.dart')),
      );
      expect(
        launcher.fileGroups.single.filePaths[1],
        endsWith(p.join('lib', 'two.dart')),
      );
    },
  );
  testWidgets('git diff panel shows relative paths in flat rows', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitRepositoryStateResult = const GitRepositoryState(
        branch: 'main',
        upstream: 'origin/main',
      )
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/foo.dart',
            area: .unstaged,
            status: .modified,
          ),
          GitChangeEntry(
            path: 'test/foo.dart',
            area: .unstaged,
            status: .modified,
          ),
        ],
      );

    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          gitBackendProvider.overrideWithValue(backend),
          sourceControlWatcherProvider.overrideWithValue(
            FakeSourceControlWatcher(),
          ),
          settingsControllerProvider.overrideWith(
            () => _PanelSettingsController(.defaults),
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
              height: 420,
              child: WorkspaceGitDiffPanel(
                workspace: _workspace(),
                sourceControlScope: _sourceControlScope(),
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

    expect(find.text('lib/foo.dart'), findsOneWidget);
    expect(find.text('test/foo.dart'), findsOneWidget);
    expect(find.text('foo.dart'), findsNothing);
  });

  testWidgets('stage all dispatches workspace scoped stage', (tester) async {
    final backend = FakeGitBackend()
      ..gitRepositoryStateResult = const GitRepositoryState(
        branch: 'main',
        upstream: 'origin/main',
      )
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/new.dart',
            area: .untracked,
            status: .untracked,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    await tester.tap(find.text('Stage All'));
    await tester.pumpAndSettle();

    expect(
      backend.calls.where((call) => call.method == 'stage').single.args,
      <String, Object?>{'path': '/tmp/project', 'filePath': null},
    );
  });

  testWidgets('focused source control root scopes actions and diff tabs', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitRepositoryStateResult = const GitRepositoryState(
        branch: 'main',
        upstream: 'origin/main',
      )
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/new.dart',
            area: .untracked,
            status: .untracked,
          ),
        ],
      );
    final opened =
        <
          ({
            String? relativePath,
            String? gitDiffRoot,
            WorkspaceGitDiffScope scope,
          })
        >[];
    final workspace = _workspace(path: '/tmp/project');
    final sourceControlScope = WorkspaceSourceControlScope(
      workspaceId: workspace.id,
      workspacePath: workspace.path,
      path: '/tmp/project/packages/app',
      relativeRoot: 'packages/app',
    );
    var cleared = false;

    await _pumpPanel(
      tester,
      backend: backend,
      workspace: workspace,
      sourceControlScope: sourceControlScope,
      onClearSourceControlRoot: () => cleared = true,
      onOpenGitDiff:
          ({
            area,
            relativePath,
            gitDiffRoot,
            required scope,
            bool preview = false,
          }) async {
            opened.add((
              relativePath: relativePath,
              gitDiffRoot: gitDiffRoot,
              scope: scope,
            ));
          },
    );
    await tester.pumpAndSettle();

    expect(find.textContaining('packages/app'), findsOneWidget);

    await tester.tap(find.byTooltip('All Changes'));
    await tester.pumpAndSettle();

    expect(opened.single.relativePath, isNull);
    expect(opened.single.gitDiffRoot, 'packages/app');
    expect(opened.single.scope, WorkspaceGitDiffScope.all);

    await tester.tap(find.text('Stage All'));
    await tester.pumpAndSettle();

    expect(
      backend.calls.where((call) => call.method == 'stage').single.args,
      <String, Object?>{'path': '/tmp/project/packages/app', 'filePath': null},
    );

    await tester.tap(find.byTooltip('Clear Source Control Root'));
    await tester.pumpAndSettle();

    expect(cleared, isTrue);
  });

  testWidgets(
    'commit expansion survives history reloads and prunes removed commits',
    (tester) async {
      GitHistoryResult history(String id, String subject) => GitHistoryResult(
        currentRef: GitHistoryItemRef(
          id: 'refs/heads/main',
          name: 'main',
          revision: id,
        ),
        hasIncomingChanges: false,
        hasOutgoingChanges: false,
        hasMore: false,
        limit: 50,
        items: <GitHistoryItem>[
          GitHistoryItem(
            id: id,
            parentIds: const <String>[],
            subject: subject,
            message: subject,
          ),
        ],
      );

      final watcher = FakeSourceControlWatcher();
      final backend = FakeGitBackend()
        ..gitRepositoryStateResult = const GitRepositoryState(
          branch: 'main',
          upstream: 'origin/main',
        )
        ..gitHistoryResult = history('abc123456789', 'Add Feature')
        ..gitCommitCompareResult = const GitCommitCompareResult(
          summary: GitCommitCompareSummary(
            commitOid: 'abc123456789',
            parentOid: null,
            compareRef: 'abc1234',
            baseRef: 'empty-tree',
            changedFiles: 1,
            status: .ready,
          ),
          entries: <GitCommitChangeEntry>[
            GitCommitChangeEntry(
              path: 'lib/new.dart',
              oldPath: 'lib/old.dart',
              status: .renamed,
            ),
          ],
        );

      await _pumpPanel(tester, backend: backend, watcher: watcher);
      await tester.pumpAndSettle();
      await tester.tap(find.text('COMMITS'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Add Feature'));
      await tester.pumpAndSettle();

      final commitFile = find.textContaining('lib/old.dart -> lib/new.dart');
      expect(commitFile, findsOneWidget);

      backend.gitHistoryResult = history('abc123456789', 'Add Feature');
      watcher.emitChange();
      await tester.pump(const Duration(milliseconds: 300));
      await tester.pumpAndSettle();

      expect(commitFile, findsOneWidget);
      expect(
        backend.calls.where((call) => call.method == 'commitCompare'),
        hasLength(1),
      );

      backend.gitHistoryResult = history('def987654321', 'Replacement Commit');
      watcher.emitChange();
      await tester.pump(const Duration(milliseconds: 300));
      await tester.pumpAndSettle();

      expect(find.text('Add Feature'), findsNothing);
      expect(find.text('Replacement Commit'), findsOneWidget);

      backend.gitHistoryResult = history('abc123456789', 'Add Feature');
      watcher.emitChange();
      await tester.pump(const Duration(milliseconds: 300));
      await tester.pumpAndSettle();

      expect(find.text('Add Feature'), findsOneWidget);
      expect(commitFile, findsNothing);
    },
  );

  testWidgets('collapsed commits panel reloads after successful git actions', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitRepositoryStateResult = const GitRepositoryState(
        branch: 'main',
        upstream: 'origin/main',
      )
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/new.dart',
            area: .untracked,
            status: .untracked,
          ),
        ],
      )
      ..gitHistoryResult = const GitHistoryResult(
        currentRef: GitHistoryItemRef(
          id: 'refs/heads/main',
          name: 'main',
          revision: 'old123',
        ),
        hasIncomingChanges: false,
        hasOutgoingChanges: false,
        hasMore: false,
        limit: 50,
        items: <GitHistoryItem>[
          GitHistoryItem(
            id: 'old123',
            parentIds: <String>[],
            subject: 'Old Commit',
            message: 'Old Commit',
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    await tester.tap(find.text('COMMITS'));
    await tester.pumpAndSettle();
    expect(find.text('Old Commit'), findsOneWidget);

    await tester.tap(find.text('COMMITS'));
    await tester.pumpAndSettle();
    backend.gitHistoryResult = const GitHistoryResult(
      currentRef: GitHistoryItemRef(
        id: 'refs/heads/main',
        name: 'main',
        revision: 'new123',
      ),
      hasIncomingChanges: false,
      hasOutgoingChanges: false,
      hasMore: false,
      limit: 50,
      items: <GitHistoryItem>[
        GitHistoryItem(
          id: 'new123',
          parentIds: <String>['old123'],
          subject: 'New Commit',
          message: 'New Commit',
        ),
      ],
    );

    await tester.tap(find.text('Stage All'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('COMMITS'));
    await tester.pumpAndSettle();

    expect(find.text('New Commit'), findsOneWidget);
    expect(
      backend.calls.where((call) => call.method == 'history'),
      hasLength(2),
    );
  });

  testWidgets('collapsed commits panel ignores stale in-flight history loads', (
    tester,
  ) async {
    final firstHistory = Completer<GitHistoryResult>();
    final backend = FakeGitBackend()
      ..gitRepositoryStateResult = const GitRepositoryState(
        branch: 'main',
        upstream: 'origin/main',
      )
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/new.dart',
            area: .untracked,
            status: .untracked,
          ),
        ],
      )
      ..gitHistoryResultQueue.add(firstHistory.future);

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    await tester.tap(find.text('COMMITS'));
    await tester.pump();
    await tester.tap(find.text('COMMITS'));
    await tester.pump();

    backend.gitHistoryResult = const GitHistoryResult(
      currentRef: GitHistoryItemRef(
        id: 'refs/heads/main',
        name: 'main',
        revision: 'new123',
      ),
      hasIncomingChanges: false,
      hasOutgoingChanges: false,
      hasMore: false,
      limit: 50,
      items: <GitHistoryItem>[
        GitHistoryItem(
          id: 'new123',
          parentIds: <String>[],
          subject: 'New Commit',
          message: 'New Commit',
        ),
      ],
    );
    await tester.tap(find.text('Stage All'));
    await tester.pumpAndSettle();

    firstHistory.complete(
      const GitHistoryResult(
        currentRef: GitHistoryItemRef(
          id: 'refs/heads/main',
          name: 'main',
          revision: 'old123',
        ),
        hasIncomingChanges: false,
        hasOutgoingChanges: false,
        hasMore: false,
        limit: 50,
        items: <GitHistoryItem>[
          GitHistoryItem(
            id: 'old123',
            parentIds: <String>[],
            subject: 'Old Commit',
            message: 'Old Commit',
          ),
        ],
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('COMMITS'));
    await tester.pumpAndSettle();

    expect(find.text('New Commit'), findsOneWidget);
    expect(find.text('Old Commit'), findsNothing);
    expect(
      backend.calls.where((call) => call.method == 'history'),
      hasLength(2),
    );
  });

  testWidgets(
    'expanded commits panel reloads when watch summary is unchanged',
    (tester) async {
      final watcher = FakeSourceControlWatcher();
      final backend = FakeGitBackend()
        ..gitRepositoryStateResult = const GitRepositoryState(
          branch: 'main',
          upstream: 'origin/main',
          headMessage: 'Old Commit',
        )
        ..gitHistoryResult = const GitHistoryResult(
          currentRef: GitHistoryItemRef(
            id: 'refs/heads/main',
            name: 'main',
            revision: 'old123',
          ),
          hasIncomingChanges: false,
          hasOutgoingChanges: false,
          hasMore: false,
          limit: 50,
          items: <GitHistoryItem>[
            GitHistoryItem(
              id: 'old123',
              parentIds: <String>[],
              subject: 'Old Commit',
              message: 'Old Commit',
            ),
          ],
        );

      await _pumpPanel(tester, backend: backend, watcher: watcher);
      await tester.pumpAndSettle();

      await tester.tap(find.text('COMMITS'));
      await tester.pumpAndSettle();
      expect(find.text('Old Commit'), findsOneWidget);

      backend
        ..gitRepositoryStateResult = const GitRepositoryState(
          branch: 'main',
          upstream: 'origin/main',
          headMessage: 'Old Commit',
        )
        ..gitHistoryResult = const GitHistoryResult(
          currentRef: GitHistoryItemRef(
            id: 'refs/heads/main',
            name: 'main',
            revision: 'new123',
          ),
          hasIncomingChanges: false,
          hasOutgoingChanges: false,
          hasMore: false,
          limit: 50,
          items: <GitHistoryItem>[
            GitHistoryItem(
              id: 'new123',
              parentIds: <String>['old123'],
              subject: 'New Commit',
              message: 'New Commit',
            ),
          ],
        );
      watcher.emitChange();
      await tester.pump(const Duration(milliseconds: 300));
      await tester.pumpAndSettle();

      expect(find.text('New Commit'), findsOneWidget);
      expect(find.text('Old Commit'), findsNothing);
      expect(
        backend.calls.where((call) => call.method == 'history'),
        hasLength(2),
      );
    },
  );

  testWidgets('file actions stage and unstage selected paths', (tester) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/new.dart',
            area: .untracked,
            status: .untracked,
          ),
          GitChangeEntry(
            path: 'lib/staged.dart',
            area: .staged,
            status: .modified,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Stage').last);
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Unstage').last);
    await tester.pumpAndSettle();

    expect(
      backend.calls
          .where((call) => call.method == 'stage')
          .map((call) => call.args['filePath']),
      contains('lib/new.dart'),
    );
    expect(
      backend.calls
          .where((call) => call.method == 'unstage')
          .map((call) => call.args['filePath']),
      contains('lib/staged.dart'),
    );
  });

  testWidgets('rename file actions include source and destination paths', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/new.dart',
            oldPath: 'lib/old.dart',
            area: .untracked,
            status: .renamed,
          ),
          GitChangeEntry(
            path: 'lib/dirty_new.dart',
            oldPath: 'lib/dirty_old.dart',
            area: .unstaged,
            status: .renamed,
          ),
          GitChangeEntry(
            path: 'lib/staged_new.dart',
            oldPath: 'lib/staged_old.dart',
            area: .staged,
            status: .renamed,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Stage').last);
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Unstage').last);
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Discard').last);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Discard').last);
    await tester.pumpAndSettle();

    expect(
      backend.calls
          .where((call) => call.method == 'stage')
          .map((call) => call.args['filePath']),
      containsAllInOrder(<String>['lib/old.dart', 'lib/new.dart']),
    );
    expect(
      backend.calls
          .where((call) => call.method == 'unstage')
          .map((call) => call.args['filePath']),
      containsAllInOrder(<String>[
        'lib/staged_old.dart',
        'lib/staged_new.dart',
      ]),
    );
    expect(
      backend.calls
          .where((call) => call.method == 'discard')
          .map((call) => call.args['filePath']),
      containsAllInOrder(<String>['lib/old.dart', 'lib/new.dart']),
    );
  });

  testWidgets('discard requires confirmation before backend call', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/changed.dart',
            area: .unstaged,
            status: .modified,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Discard').last);
    await tester.pumpAndSettle();
    expect(backend.calls.where((call) => call.method == 'discard'), isEmpty);

    await tester.tap(find.text('Discard').last);
    await tester.pumpAndSettle();

    expect(
      backend.calls.where((call) => call.method == 'discard').single.args,
      <String, Object?>{'path': '/tmp/project', 'filePath': 'lib/changed.dart'},
    );
  });

  testWidgets('failed source control actions keep current changes visible', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..pushError = const GitCliException('rejected push')
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/foo.dart',
            area: .unstaged,
            status: .modified,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Source Control Actions'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Push'));
    await tester.pumpAndSettle();

    expect(find.text('lib/foo.dart'), findsOneWidget);

    expect(find.byTooltip('Refresh'), findsOneWidget);
  });

  testWidgets('manual refresh does not wait for repository re-detection', (
    tester,
  ) async {
    final backend = FakeGitBackend();
    final repositoryGate = Completer<void>();
    await _pumpPanel(
      tester,
      backend: backend,
      onRefreshRepository: () => repositoryGate.future,
    );
    await tester.pumpAndSettle();
    backend.gitStatusResult = const GitStatusResult(
      entries: [
        GitChangeEntry(
          path: 'lib/new_file.dart',
          area: GitChangeArea.untracked,
          status: GitChangeStatus.untracked,
        ),
      ],
    );
    await tester.tap(find.byTooltip('Refresh'));
    await tester.pumpAndSettle();
    expect(find.text('lib/new_file.dart'), findsOneWidget);
    repositoryGate.complete();
    await tester.pump();
  });
  testWidgets('refresh stays available after initial load failure', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..statusError = const GitInternalException('index locked');

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    expect(find.text('index locked'), findsOneWidget);

    expect(find.byTooltip('Refresh'), findsOneWidget);

    backend.statusError = null;
    backend.gitStatusResult = const GitStatusResult(
      entries: <GitChangeEntry>[],
    );
    await tester.tap(find.byTooltip('Refresh'));
    await tester.pumpAndSettle();

    expect(find.text('No changes'), findsOneWidget);
    expect(
      backend.calls.where((call) => call.method == 'status').length,
      greaterThanOrEqualTo(2),
    );
  });

  testWidgets('stash is disabled for untracked-only changes', (tester) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/new.dart',
            area: .untracked,
            status: .untracked,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Source Control Actions'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Stash'));
    await tester.pumpAndSettle();

    expect(backend.calls.where((call) => call.method == 'stash'), isEmpty);
  });

  testWidgets('commit uses message and staged entries only', (tester) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/staged.dart',
            area: .staged,
            status: .modified,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    await tester.enterText(_messageField(), 'commit staged file');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Commit'));
    await tester.pumpAndSettle();

    expect(
      backend.calls.where((call) => call.method == 'commit').single.args,
      <String, Object?>{
        'path': '/tmp/project',
        'message': 'commit staged file',
      },
    );
    final editableText = _messageEditable(tester);
    expect(editableText.controller.text, isEmpty);
  });

  testWidgets('amend opens head message and submits edited text', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitRepositoryStateResult = const GitRepositoryState(
        branch: 'main',
        upstream: 'origin/main',
        headMessage: 'previous commit message',
      )
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/staged.dart',
            area: .staged,
            status: .modified,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Source Control Actions'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Commit Amend'));
    await tester.pumpAndSettle();

    expect(find.text('Amend Commit'), findsOneWidget);
    final amendField = find.byWidgetPredicate(
      (widget) =>
          widget is TextField &&
          widget.controller?.text == 'previous commit message',
    );
    expect(amendField, findsOneWidget);

    await tester.enterText(amendField, 'edited commit message');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Amend'));
    await tester.pumpAndSettle();

    expect(
      backend.calls.where((call) => call.method == 'amendCommit').single.args,
      <String, Object?>{
        'path': '/tmp/project',
        'message': 'edited commit message',
      },
    );
    expect(_messageEditable(tester).controller.text, isEmpty);
  });

  testWidgets('amend is disabled without staged changes', (tester) async {
    final backend = FakeGitBackend()
      ..gitRepositoryStateResult = const GitRepositoryState(
        branch: 'main',
        upstream: 'origin/main',
        headMessage: 'previous commit message',
      )
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/unstaged.dart',
            area: .unstaged,
            status: .modified,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Source Control Actions'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Commit Amend'));
    await tester.pumpAndSettle();

    expect(
      backend.calls.where((call) => call.method == 'amendCommit'),
      isEmpty,
    );
    expect(find.text('Amend Commit'), findsNothing);
  });

  testWidgets('failed commit keeps the typed message', (tester) async {
    final backend = FakeGitBackend()
      ..commitError = const GitInternalException('index locked')
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/staged.dart',
            area: .staged,
            status: .modified,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    await tester.enterText(_messageField(), 'commit that fails');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Commit'));
    await tester.pumpAndSettle();

    expect(
      backend.calls.where((call) => call.method == 'commit').single.args,
      <String, Object?>{'path': '/tmp/project', 'message': 'commit that fails'},
    );
    final editableText = _messageEditable(tester);
    expect(editableText.controller.text, 'commit that fails');
  });

  testWidgets('commit message clears when workspace path changes', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/staged.dart',
            area: .staged,
            status: .modified,
          ),
        ],
      );

    await _pumpPanel(
      tester,
      backend: backend,
      workspace: _workspace(id: 'workspace-a', path: '/tmp/project-a'),
    );
    await tester.pumpAndSettle();
    await tester.enterText(_messageField(), 'message for workspace a');
    await tester.pumpAndSettle();
    expect(find.text('message for workspace a'), findsOneWidget);

    await _pumpPanel(
      tester,
      backend: backend,
      workspace: _workspace(id: 'workspace-b', path: '/tmp/project-b'),
    );
    await tester.pumpAndSettle();

    final editableText = _messageEditable(tester);
    expect(editableText.controller.text, isEmpty);
  });

  testWidgets('generated commit message is ignored after workspace changes', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/staged.dart',
            area: .staged,
            status: .modified,
          ),
        ],
      );
    final service = _FakeAiAssistService();

    await _pumpPanel(
      tester,
      backend: backend,
      service: service,
      workspace: _workspace(id: 'workspace-a', path: '/tmp/project-a'),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Generate commit message with AI'));
    await tester.pump();
    expect(service.requests.single.workspacePath, '/tmp/project-a');

    await _pumpPanel(
      tester,
      backend: backend,
      service: service,
      workspace: _workspace(id: 'workspace-b', path: '/tmp/project-b'),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Generate commit message with AI'));
    await tester.pump();
    expect(service.requests.last.workspacePath, '/tmp/project-b');

    service.completeAt(0, 'feat: stale message');
    await tester.pump();

    expect(find.text('Generating with AI'), findsOneWidget);
    expect(find.byTooltip('Stop generating commit message'), findsOneWidget);
    expect(find.byIcon(AleraIcons.stop), findsNothing);
    expect(tester.widget<TextField>(_messageField()).enabled, isFalse);
    expect(_messageEditable(tester).controller.text, isEmpty);

    final gesture = await tester.createGesture(kind: .mouse);
    await gesture.addPointer();
    await gesture.moveTo(
      tester.getCenter(find.byTooltip('Stop generating commit message')),
    );
    await tester.pump(const Duration(milliseconds: 150));

    expect(find.byIcon(AleraIcons.stop), findsOneWidget);
    await gesture.removePointer();

    service.completeAt(1, 'feat: workspace b message');
    await tester.pumpAndSettle();

    expect(
      _messageEditable(tester).controller.text,
      'feat: workspace b message',
    );
    expect(service.canceled, <String>[
      '/tmp/project-a::${AiAssistOperation.commitMessage.key}',
    ]);
  });

  testWidgets('running commit message generation is canceled on dispose', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/staged.dart',
            area: .staged,
            status: .modified,
          ),
        ],
      );
    final service = _FakeAiAssistService();

    await _pumpPanel(
      tester,
      backend: backend,
      service: service,
      workspace: _workspace(path: '/tmp/project-a'),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Generate commit message with AI'));
    await tester.pump();

    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pump();

    expect(service.canceled, <String>[
      '/tmp/project-a::${AiAssistOperation.commitMessage.key}',
    ]);
  });

  test('sync without upstream fails before pull or push', () async {
    final backend = FakeGitBackend()
      ..gitRepositoryStateResult = const GitRepositoryState(branch: 'feature');
    final container = ProviderContainer(
      overrides: [
        gitBackendProvider.overrideWithValue(backend),
        sourceControlWatcherProvider.overrideWithValue(
          FakeSourceControlWatcher(),
        ),
      ],
    );
    addTearDown(container.dispose);
    final provider = workspaceSourceControlControllerProvider('/tmp/project');
    final subscription = container.listen(provider, (_, _) {});
    addTearDown(subscription.close);
    await container.read(provider.future);

    await expectLater(
      container.read(provider.notifier).sync(),
      throwsA(isA<NoUpstreamException>()),
    );

    expect(backend.calls.where((call) => call.method == 'pull'), isEmpty);
    expect(backend.calls.where((call) => call.method == 'push'), isEmpty);
  });

  testWidgets(
    'sync is disabled without upstream while push remains available',
    (tester) async {
      final backend = FakeGitBackend()
        ..gitRepositoryStateResult = const GitRepositoryState(
          branch: 'feature',
        );

      await _pumpPanel(tester, backend: backend);
      await tester.pumpAndSettle();

      await tester.tap(find.byTooltip('Source Control Actions'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Sync'));
      await tester.pumpAndSettle();
      expect(backend.calls.where((call) => call.method == 'pull'), isEmpty);
      expect(backend.calls.where((call) => call.method == 'push'), isEmpty);

      await tester.tap(find.text('Push'));
      await tester.pumpAndSettle();
      expect(backend.calls.where((call) => call.method == 'push'), isNotEmpty);
    },
  );

  testWidgets('stash pop opens selector and pops selected stash', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(entries: <GitChangeEntry>[])
      ..gitStashEntries = const <GitStashEntry>[
        GitStashEntry(
          index: 0,
          reference: 'stash@{0}',
          message: 'wip on main',
          oid: 'abc123',
        ),
      ];

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Source Control Actions'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Stash Pop'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('stash@{0}'));
    await tester.pumpAndSettle();

    expect(
      backend.calls.where((call) => call.method == 'stashPop').single.args,
      <String, Object?>{'path': '/tmp/project', 'stashIndex': 0},
    );
  });

  testWidgets('restores the change list offset when the panel comes back', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = GitStatusResult(
        entries: <GitChangeEntry>[
          for (var index = 0; index < 80; index++)
            GitChangeEntry(
              path: 'lib/file_$index.dart',
              area: .unstaged,
              status: .modified,
            ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();
    final changeList = find.byKey(
      const PageStorageKey<String>('git-diff-changes:/tmp/project'),
    );
    await tester.drag(changeList, const Offset(0, -600));
    await tester.pumpAndSettle();
    final scrolledOffset = _scrollOffset(tester, changeList);
    expect(scrolledOffset, greaterThan(0));

    await _pumpPanel(tester, backend: backend, showPanel: false);
    await tester.pumpAndSettle();
    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    expect(_scrollOffset(tester, changeList), scrolledOffset);
  });

  testWidgets(
    'Ctrl+F refocuses source control file filter from commit message',
    (tester) async {
      final backend = FakeGitBackend()
        ..gitStatusResult = const GitStatusResult(
          entries: <GitChangeEntry>[
            GitChangeEntry(
              path: 'lib/visible.dart',
              area: .unstaged,
              status: .modified,
            ),
          ],
        );

      await _pumpPanel(tester, backend: backend);
      await tester.pumpAndSettle();
      await tester.enterText(_filterField(), 'visible');
      await tester.pumpAndSettle();

      await tester.tap(_messageField());
      await tester.pump();
      expect(_messageEditable(tester).focusNode.hasFocus, isTrue);
      expect(_filterEditable(tester).focusNode.hasFocus, isFalse);

      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyF);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      await tester.pump();

      expect(_filterEditable(tester).focusNode.hasFocus, isTrue);
      expect(
        tester.widget<TextField>(_filterField()).controller!.text,
        'visible',
      );
      expect(
        tester.widget<TextField>(_filterField()).controller!.selection,
        const TextSelection(baseOffset: 0, extentOffset: 7),
      );

      // Repeated Ctrl+F selects the existing query, even if it has a caret.
      tester.widget<TextField>(_filterField()).controller!.selection =
          const TextSelection.collapsed(offset: 3);
      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyF);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      await tester.pump();
      expect(
        tester.widget<TextField>(_filterField()).controller!.selection,
        const TextSelection(baseOffset: 0, extentOffset: 7),
      );
    },
  );

  testWidgets('Ctrl+F from source control change rows focuses filter', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/visible.dart',
            area: .unstaged,
            status: .modified,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();
    await tester.tap(_filterField());
    await tester.pump();
    expect(_filterEditable(tester).focusNode.hasFocus, isTrue);

    await tester.tap(find.text('lib/visible.dart').first);
    await tester.pump();
    expect(_filterEditable(tester).focusNode.hasFocus, isFalse);

    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyF);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pump();
    expect(_filterEditable(tester).focusNode.hasFocus, isTrue);
  });

  testWidgets('source control uses Cmd+F on macOS and leaves Ctrl+F alone', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/visible.dart',
            area: .unstaged,
            status: .modified,
          ),
        ],
      );
    await _pumpPanel(tester, backend: backend, platform: TargetPlatform.macOS);
    await tester.pumpAndSettle();
    await tester.tap(_messageField());
    await tester.pump();

    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyF);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pump();
    expect(_messageEditable(tester).focusNode.hasFocus, isTrue);
    expect(_filterEditable(tester).focusNode.hasFocus, isFalse);

    await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyF);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
    await tester.pump();
    expect(_filterEditable(tester).focusNode.hasFocus, isTrue);
  });

  testWidgets('Ctrl+Shift+F is reserved for workspace-wide file search', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/visible.dart',
            area: .unstaged,
            status: .modified,
          ),
        ],
      );
    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();
    await tester.tap(_messageField());
    await tester.pump();

    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyF);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pump();
    expect(_messageEditable(tester).focusNode.hasFocus, isTrue);
    expect(_filterEditable(tester).focusNode.hasFocus, isFalse);
  });

  testWidgets('source control file filter can undo and redo search query', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/visible.dart',
            area: .unstaged,
            status: .modified,
          ),
          GitChangeEntry(
            path: 'test/hidden.dart',
            area: .unstaged,
            status: .modified,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();
    await tester.enterText(_filterField(), 'visible');
    await tester.pump(const Duration(milliseconds: 700));
    await tester.enterText(_filterField(), 'hidden');
    await tester.pump(const Duration(milliseconds: 700));

    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyZ);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    expect(
      tester.widget<TextField>(_filterField()).controller?.text,
      'visible',
    );
    expect(find.text('lib/visible.dart'), findsOneWidget);
    expect(find.text('test/hidden.dart'), findsNothing);

    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyY);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    expect(tester.widget<TextField>(_filterField()).controller?.text, 'hidden');
    expect(find.text('lib/visible.dart'), findsNothing);
    expect(find.text('test/hidden.dart'), findsOneWidget);
  });

  testWidgets('filter narrows visible files without flattening groups', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/visible.dart',
            area: .unstaged,
            status: .modified,
          ),
          GitChangeEntry(
            path: 'test/hidden.dart',
            area: .untracked,
            status: .untracked,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    // Like Explorer, Source Control keeps its filter mounted at all times.
    expect(_filterField(), findsOneWidget);
    expect(find.byTooltip('Search Files'), findsNothing);
    expect(find.byTooltip('Hide File Filter'), findsNothing);
    await tester.tap(_messageField());
    await tester.pumpAndSettle();
    expect(_messageEditable(tester).focusNode.hasFocus, isTrue);

    await tester.tap(_filterField());
    await tester.pumpAndSettle();

    expect(_filterEditable(tester).focusNode.hasFocus, isTrue);

    await tester.enterText(_filterField(), 'vse');
    await tester.pumpAndSettle();

    expect(find.text('Unstaged'), findsOneWidget);
    expect(find.text('lib/visible.dart'), findsOneWidget);
    expect(find.text('test/hidden.dart'), findsNothing);

    await tester.tap(find.byTooltip('Clear'));
    await tester.pumpAndSettle();

    expect(_filterField(), findsOneWidget);
    expect(find.text('lib/visible.dart'), findsOneWidget);
    expect(find.text('test/hidden.dart'), findsOneWidget);
  });

  testWidgets('restores collapsed change state after switching workspaces', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/dirty.dart',
            area: .unstaged,
            status: .modified,
          ),
        ],
      );
    final workspaceA = _workspace(id: 'workspace-a', path: '/tmp/project-a');
    final workspaceB = _workspace(id: 'workspace-b', path: '/tmp/project-b');

    await _pumpPanel(tester, backend: backend, workspace: workspaceA);
    await tester.pumpAndSettle();
    expect(find.text('lib/dirty.dart'), findsOneWidget);

    await tester.tap(find.byTooltip('Collapse All'));
    await tester.pumpAndSettle();
    expect(find.text('lib/dirty.dart'), findsNothing);

    await _pumpPanel(tester, backend: backend, workspace: workspaceB);
    await tester.pumpAndSettle();
    expect(find.text('lib/dirty.dart'), findsOneWidget);

    await _pumpPanel(tester, backend: backend, workspace: workspaceA);
    await tester.pumpAndSettle();
    expect(find.text('lib/dirty.dart'), findsNothing);
    expect(find.byTooltip('Expand All'), findsOneWidget);
  });

  testWidgets(
    'restored expanded commits reload after switching away and back',
    (tester) async {
      GitHistoryResult history(String id, String subject) => GitHistoryResult(
        currentRef: GitHistoryItemRef(
          id: 'refs/heads/main',
          name: 'main',
          revision: id,
        ),
        hasIncomingChanges: false,
        hasOutgoingChanges: false,
        hasMore: false,
        limit: 50,
        items: <GitHistoryItem>[
          GitHistoryItem(
            id: id,
            parentIds: const <String>[],
            subject: subject,
            message: subject,
          ),
        ],
      );

      final backend = FakeGitBackend()
        ..gitHistoryResultQueue.addAll(<Future<GitHistoryResult>>[
          Future<GitHistoryResult>.value(history('a-old', 'Project A First')),
          Future<GitHistoryResult>.value(history('a-new', 'Project A Return')),
        ]);
      final workspaceA = _workspace(id: 'workspace-a', path: '/tmp/project-a');
      final workspaceB = _workspace(id: 'workspace-b', path: '/tmp/project-b');

      await _pumpPanel(tester, backend: backend, workspace: workspaceA);
      await tester.pumpAndSettle();
      await tester.tap(find.text('COMMITS'));
      await tester.pumpAndSettle();
      expect(find.text('Project A First'), findsOneWidget);

      await _pumpPanel(tester, backend: backend, workspace: workspaceB);
      await tester.pumpAndSettle();
      expect(find.text('Project A First'), findsNothing);

      await _pumpPanel(tester, backend: backend, workspace: workspaceA);
      await tester.pumpAndSettle();

      expect(find.text('Project A Return'), findsOneWidget);
      expect(find.byType(CircularProgressIndicator), findsNothing);
      final historyCalls = backend.calls
          .where((call) => call.method == 'history')
          .toList(growable: false);
      expect(historyCalls, hasLength(2));
      expect(historyCalls.last.args['path'], '/tmp/project-a');
    },
  );
  testWidgets('sections and visible rows can be collapsed together', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/dirty.dart',
            area: .unstaged,
            status: .modified,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend);
    await tester.pumpAndSettle();

    expect(find.text('lib/dirty.dart'), findsOneWidget);

    await tester.tap(find.byTooltip('Collapse All'));
    await tester.pumpAndSettle();

    expect(find.text('Unstaged'), findsOneWidget);
    expect(find.text('lib/dirty.dart'), findsNothing);

    await tester.tap(find.byTooltip('Expand All'));
    await tester.pumpAndSettle();

    expect(find.text('lib/dirty.dart'), findsOneWidget);
  });

  testWidgets('section and folder actions dispatch scoped area operations', (
    tester,
  ) async {
    final backend = FakeGitBackend()
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/src/dirty.dart',
            area: .unstaged,
            status: .modified,
          ),
        ],
      );

    await _pumpPanel(tester, backend: backend, viewMode: .tree);
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('Stage').first);
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Stage').at(2));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Discard').at(2));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Discard').last);
    await tester.pumpAndSettle();

    expect(
      backend.calls.where((call) => call.method == 'stageArea').first.args,
      <String, Object?>{
        'path': '/tmp/project',
        'area': GitChangeArea.unstaged,
        'filePath': null,
      },
    );
    expect(
      backend.calls.where((call) => call.method == 'stageArea').last.args,
      <String, Object?>{
        'path': '/tmp/project',
        'area': GitChangeArea.unstaged,
        'filePath': 'lib/src',
      },
    );
    expect(
      backend.calls.where((call) => call.method == 'discardArea').single.args,
      <String, Object?>{
        'path': '/tmp/project',
        'area': GitChangeArea.unstaged,
        'filePath': 'lib/src',
      },
    );
  });
}

Future<void> _pumpPanel(
  WidgetTester tester, {
  required FakeGitBackend backend,
  Workspace? workspace,
  GitDiffViewMode viewMode = GitDiffViewMode.flat,
  GitDiffGroupMode groupMode = GitDiffGroupMode.byArea,
  WorkspaceSourceControlScope? sourceControlScope,
  FakeSourceControlWatcher? watcher,
  Future<void> Function()? onRefreshRepository,
  AiAssistService? service,
  AleraSettings settings = AleraSettings.defaults,
  OpenGitDiffTabCallback? onOpenGitDiff,
  OpenGitCommitDiffTabCallback? onOpenGitCommitDiff,
  OpenGitDiffTabCallback? onOpenGitDiffBeside,
  OpenGitCommitDiffTabCallback? onOpenGitCommitDiffBeside,
  ValueChanged<String>? onOpenFile,
  ExternalEditorLauncher? externalEditorLauncher,
  WorkspaceFolderOpener? workspaceFolderOpener,
  ValueChanged<String>? onRevealInExplorer,
  VoidCallback? onClearSourceControlRoot,
  double width = 420,
  TargetPlatform? platform,
  bool showPanel = true,
}) {
  final resolvedWorkspace = workspace ?? _workspace();
  return tester.pumpWidget(
    ProviderScope(
      overrides: [
        gitBackendProvider.overrideWithValue(backend),
        if (workspaceFolderOpener != null)
          workspaceFolderOpenerProvider.overrideWithValue(
            workspaceFolderOpener,
          ),
        sourceControlWatcherProvider.overrideWithValue(
          watcher ?? FakeSourceControlWatcher(),
        ),
        settingsControllerProvider.overrideWith(
          () => _PanelSettingsController(settings),
        ),
        if (service != null) aiAssistServiceProvider.overrideWithValue(service),
        installedExternalEditorsProvider.overrideWith(
          (ref) async => externalEditorLauncher == null
              ? const <ExternalEditorSpec>[]
              : <ExternalEditorSpec>[
                  externalEditorSpecs[ExternalEditorKind.zed]!,
                ],
        ),
        resolvedExternalEditorProvider.overrideWith(
          (ref) async => externalEditorLauncher == null
              ? null
              : externalEditorSpecs[ExternalEditorKind.zed],
        ),
        if (externalEditorLauncher != null) ...[
          externalEditorLauncherProvider.overrideWithValue(
            externalEditorLauncher,
          ),
          externalEditorLauncherForProvider.overrideWith(
            (ref, kind) => externalEditorLauncher,
          ),
        ],
      ],
      child: MaterialApp(
        theme: platform == null ? null : ThemeData(platform: platform),
        home: Scaffold(
          body: SizedBox(
            width: width,
            height: 520,
            child: !showPanel
                ? const SizedBox.shrink()
                : WorkspaceGitDiffPanel(
                    workspace: resolvedWorkspace,
                    sourceControlScope:
                        sourceControlScope ??
                        _sourceControlScope(resolvedWorkspace),
                    viewMode: viewMode,
                    onViewModeChanged: (_) {},
                    groupMode: groupMode,
                    onGroupModeChanged: (_) {},
                    onOpenGitDiff:
                        onOpenGitDiff ??
                        ({
                          area,
                          relativePath,
                          gitDiffRoot,
                          required scope,
                          bool preview = false,
                        }) async {},
                    onOpenGitCommitDiff:
                        onOpenGitCommitDiff ??
                        ({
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
                    onOpenGitDiffBeside: onOpenGitDiffBeside,
                    onOpenGitCommitDiffBeside: onOpenGitCommitDiffBeside,
                    onOpenFile: onOpenFile,
                    onRevealInExplorer: onRevealInExplorer,
                    onClearSourceControlRoot: onClearSourceControlRoot,
                    // The test clock only moves with pumps, so a slow machine
                    // cannot turn two quick taps into separate ones.
                    now: tester.binding.clock.now,
                    onRefreshRepository: onRefreshRepository,
                  ),
          ),
        ),
      ),
    ),
  );
}

WorkspaceSourceControlScope _sourceControlScope([Workspace? workspace]) {
  final resolved = workspace ?? _workspace();
  return WorkspaceSourceControlScope(
    workspaceId: resolved.id,
    workspacePath: resolved.path,
    path: resolved.path,
  );
}

class _PanelSettingsController(final AleraSettings _settings)
    extends SettingsController {
  @override
  AleraSettings build() => _settings;
}

class _RecordingExternalEditorLauncher implements ExternalEditorLauncher {
  final List<ExternalEditorOpenRequest> fileRequests =
      <ExternalEditorOpenRequest>[];
  final List<ExternalEditorOpenFilesRequest> fileGroups =
      <ExternalEditorOpenFilesRequest>[];

  @override
  Future<ExternalEditorAvailability> checkAvailability() async =>
      const ExternalEditorAvailability(available: true);

  @override
  Future<bool> isInstalled() async => true;

  @override
  Future<ExternalEditorLaunchResult> openFile(
    ExternalEditorOpenRequest request,
  ) async {
    fileRequests.add(request);
    return ExternalEditorLaunchResultFactories.opened;
  }

  @override
  Future<ExternalEditorLaunchResult> openFiles(
    ExternalEditorOpenFilesRequest request,
  ) async {
    fileGroups.add(request);
    return ExternalEditorLaunchResultFactories.opened;
  }

  @override
  Future<ExternalEditorLaunchResult> openWorkspace(
    String workspacePath,
  ) async => ExternalEditorLaunchResultFactories.opened;
}

class _FakeAiAssistService implements AiAssistService {
  final List<AiAssistRequest> requests = <AiAssistRequest>[];
  final List<String> canceled = <String>[];
  final List<Completer<AiAssistResult>> _results =
      <Completer<AiAssistResult>>[];

  @override
  Future<AiAssistResult> generate(AiAssistRequest request) {
    requests.add(request);
    final result = Completer<AiAssistResult>();
    _results.add(result);
    return result.future;
  }

  @override
  void cancel(String workspacePath, AiAssistOperation operation) {
    canceled.add('$workspacePath::${operation.key}');
  }

  void completeAt(int index, String text) {
    _results[index].complete(AiAssistResult(text: text, agentLabel: 'Codex'));
  }
}

Finder _messageField() {
  return find.byWidgetPredicate(
    (widget) => widget is TextField && widget.decoration?.hintText == 'Message',
  );
}

Finder _filterField() {
  return find.byWidgetPredicate(
    (widget) =>
        widget is TextField && widget.decoration?.hintText == 'Filter files...',
  );
}

EditableText _filterEditable(WidgetTester tester) {
  return tester.widget<EditableText>(
    find.descendant(of: _filterField(), matching: find.byType(EditableText)),
  );
}

double _scrollOffset(WidgetTester tester, Finder scrollView) {
  return tester
      .state<ScrollableState>(
        find.descendant(of: scrollView, matching: find.byType(Scrollable)),
      )
      .position
      .pixels;
}

EditableText _messageEditable(WidgetTester tester) {
  return tester.widget<EditableText>(
    find.descendant(of: _messageField(), matching: find.byType(EditableText)),
  );
}

final class _RecordingWorkspaceFolderOpener extends WorkspaceFolderOpener {
  _RecordingWorkspaceFolderOpener()
    : super(
        processRunner: _UnusedProcessRunner(),
        platform: .windows,
        directoryExists: (_) async => true,
      );

  final List<String> revealedPaths = <String>[];
  final List<String> defaultOpenedPaths = <String>[];

  @override
  Future<WorkspaceFolderOpenResult> reveal(String path) async {
    revealedPaths.add(path);
    return const WorkspaceFolderOpenResult.success();
  }

  @override
  Future<WorkspaceFolderOpenResult> openWithDefaultApplication(
    String path,
  ) async {
    defaultOpenedPaths.add(path);
    return const WorkspaceFolderOpenResult.success();
  }
}

final class _UnusedProcessRunner implements ProcessRunner {
  @override
  Future<ProcessRunOutput> run(
    String executable,
    List<String> arguments, {
    String? workingDirectory,
    Map<String, String>? environment,
  }) {
    throw UnimplementedError();
  }

  @override
  Future<StartedProcess> start(
    String executable,
    List<String> arguments, {
    String? workingDirectory,
    Map<String, String>? environment,
    bool includeParentEnvironment = true,
  }) {
    throw UnimplementedError();
  }
}

Workspace _workspace({
  String id = 'workspace-1',
  String path = '/tmp/project',
}) {
  final now = DateTime.utc(2026, 6, 6);
  return Workspace(
    id: id,
    projectId: 'project-1',
    name: 'Main',
    path: path,
    createdAt: now,
    updatedAt: now,
    kind: .main,
    status: .active,
  );
}
