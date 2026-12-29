import 'package:alera/src/features/management_agent/application/management_bot_tabs.dart';
import 'package:alera/src/features/management_agent/application/management_bot_tabs_store.dart';
import 'package:alera/src/features/management_agent/application/management_dock_choice_store.dart';
import 'package:alera/src/features/management_agent/presentation/management_review_view.dart';
import 'package:alera/src/features/projects/domain/project.dart';
import 'package:alera/src/features/workbench/application/workbench_providers.dart';
import 'package:alera/src/features/workbench/application/workbench_controller.dart';
import 'package:alera/src/features/workbench/application/workbench_state.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:alera/src/shared/infra/git/git_providers.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import '../../unit/fake_git_backend.dart';
import '../../widget/workspace_git_history_surface_test_harness.dart';

final _now = DateTime.utc(2026, 12, 29);

Workspace _workspace(String id, String name) => Workspace(
  id: id,
  projectId: 'project-1',
  name: name,
  path: '/tmp/$id',
  createdAt: _now,
  updatedAt: _now,
  kind: .main,
  status: .active,
);

final class _Tabs implements ManagementBotTabsRepository {
  @override
  Future<ManagementBotTabsRecord> load() async =>
      (tabs: const <ManagementBotTab>[], activeId: null);
  @override
  Future<void> save(ManagementBotTabsRecord record) async {}
}

final class _Choice implements ManagementDockChoiceRepository {
  @override
  Future<String?> load() async => null;
  @override
  Future<void> save(String? sessionId) async {}
}

final class _Host implements RuntimeHostClient {
  @override
  Stream<RuntimeHostEvent> get runtimeEvents => const Stream.empty();

  @override
  Future<Object?> runtimeRequest(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]) async => switch (type) {
    'managementAgent.roomReview' => {
      'state': 'ready',
      'projectId': 'project-1',
      'projectName': 'App',
      'workspaceId': payload['workspaceId'],
      'workspaceInstanceId': '',
      'workspaceName': 'fix-login',
      'branch': 'fix/login',
      'head': 'head-oid',
      'onBase': false,
      'base': {'name': 'develop', 'mergeBase': 'base-oid'},
      'work': null,
    },
    _ => throw StateError('Unexpected $type'),
  };
}

class _Files extends WorkspaceFileService {
  final read = <String>[];
  @override
  dynamic noSuchMethod(Invocation invocation) {
    read.add('${invocation.memberName}');
    throw StateError('A review reads no editor file.');
  }
}

class _Workbench extends GitHistorySurfaceTestWorkbenchController {
  _Workbench(super.state);
  final selected = <String>[];

  @override
  Future<void> selectWorkspace({
    required Project project,
    required Workspace workspace,
    bool openInitialTerminal = true,
  }) async => selected.add(workspace.id);
}

void main() {
  late FakeGitBackend backend;
  late _Workbench workbench;

  Future<ProviderContainer> open(
    WidgetTester tester,
    ManagementReviewView view, {
    String workspace = 'other',
  }) async {
    tester.view
      ..physicalSize = const Size(1200, 700)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    const compared = GitCommitCompareResult(
      summary: GitCommitCompareSummary(
        commitOid: 'head-oid',
        parentOid: 'base-oid',
        compareRef: 'head-oid',
        baseRef: 'base-oid',
        changedFiles: 1,
        status: .ready,
      ),
      entries: [GitCommitChangeEntry(path: 'lib/login.dart', status: .added)],
    );
    const changed = GitDiffResult(
      files: [
        GitDiffFile(
          path: 'lib/login.dart',
          area: .unstaged,
          status: .modified,
          lines: [GitDiffLine.addition('+value')],
        ),
      ],
    );
    backend = gitHistoryBranchBackend()
      ..compareRangeResult = compared
      ..gitCommitCompareResult = compared
      ..gitCommitDiffResult = changed
      ..gitStatusResult = const GitStatusResult(
        entries: [
          GitChangeEntry(
            path: 'lib/login.dart',
            area: .unstaged,
            status: .modified,
          ),
        ],
      )
      ..gitDiffAllPageResult = GitDiffPage(files: changed.files);
    final project = gitHistoryProject();
    workbench = _Workbench(
      WorkbenchState(
        projects: [project],
        workspacesByProject: {
          project.id: [
            _workspace('open', 'main'),
            _workspace('other', 'fix-login'),
          ],
        },
        activeProjectId: project.id,
        activeWorkspaceId: 'open',
        bootstrapped: true,
      ),
    );
    final container = ProviderContainer(
      overrides: [
        gitBackendProvider.overrideWithValue(backend),
        workbenchControllerProvider.overrideWith(() => workbench),
        workbenchRepositoryProvider.overrideWithValue(
          GitHistoryFakeWorkbenchRepository(),
        ),
        workspaceFileServiceProvider.overrideWithValue(_Files()),
        runtimeHostClientProvider.overrideWithValue(_Host()),
        managementBotTabsRepositoryProvider.overrideWithValue(_Tabs()),
        managementDockChoiceRepositoryProvider.overrideWithValue(_Choice()),
      ],
    );
    addTearDown(container.dispose);
    final tabs = container.read(managementBotTabsProvider.notifier)..showChat();
    tabs.openFile(
      managementReviewTab(
        ManagementAgentClient(_Host().runtimeRequest),
        ManagementReviewTarget(
          workspaceId: workspace,
          workspaceName: 'fix-login',
        ),
        view,
      ),
    );
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: MaterialApp(
          home: Consumer(
            builder: (context, ref, _) {
              final state = ref.watch(managementBotTabsProvider);
              return Scaffold(
                body: state.showsFile
                    ? IndexedStack(
                        index: state.files.indexWhere(
                          (file) => file.id == state.fileId,
                        ),
                        children: [for (final file in state.files) file.view],
                      )
                    : Text(state.visible ? 'the chat' : 'the worktree'),
              );
            },
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    return container;
  }

  testWidgets('a branch is compared without going to its worktree', (
    tester,
  ) async {
    final container = await open(tester, ManagementReviewView.changes);
    expect(find.text('App › fix-login › fix/login'), findsOneWidget);
    expect(
      find.byKey(const ValueKey('branch-compare-row-lib/login.dart')),
      findsOneWidget,
    );
    expect(find.text('Update Comparison'), findsNothing);
    expect(find.byTooltip('Open File'), findsNothing);
    final [call, ...] = backend.calls
        .where((call) => call.method == 'compareRange')
        .toList();
    expect(call.args['path'], '/tmp/other');
    expect(workbench.selected, isEmpty);

    await tester.tap(find.text('Uncommitted'));
    await tester.pumpAndSettle();
    expect(find.textContaining('lib/login.dart'), findsWidgets);
    expect(find.byTooltip('Open File'), findsNothing);

    backend.gitStatusResult = const GitStatusResult(entries: []);
    backend.gitDiffAllPageResult = const GitDiffPage(files: []);
    await tester.tap(find.byKey(const Key('management-review-refresh')));
    await tester.pumpAndSettle();
    expect(find.text('There are no uncommitted changes.'), findsOneWidget);

    // Closing leads back to the chat, and only the button to the worktree.
    final tabs = container.read(managementBotTabsProvider.notifier);
    tabs.closeFile(container.read(managementBotTabsProvider).fileId!);
    await tester.pumpAndSettle();
    expect(find.text('the chat'), findsOneWidget);
    expect(workbench.selected, isEmpty);
  });

  testWidgets('the graph only looks, and a commit opens beside it', (
    tester,
  ) async {
    final container = await open(tester, ManagementReviewView.graph);
    expect(
      find.byKey(const ValueKey('git-history-compare-branches')),
      findsNothing,
    );
    await tester.tap(
      find.text('Feature Commit'),
      buttons: kSecondaryMouseButton,
    );
    await tester.pumpAndSettle();
    expect(find.text('Copy Commit Hash'), findsOneWidget);
    for (final changing in ['Checkout Commit', 'Revert Commit', 'Add Tag…']) {
      expect(find.text(changing), findsNothing);
    }
    await tester.tapAt(Offset.zero);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Feature Commit'));
    await tester.pumpAndSettle();
    final state = container.read(managementBotTabsProvider);
    expect(state.files, hasLength(2));
    expect(state.files.last.name, 'Feature Commit');
    expect(state.files.last.place, 'App › fix-login › fix/login');
    expect(
      find.byKey(const ValueKey('branch-compare-row-lib/login.dart')),
      findsOneWidget,
    );
    container
        .read(managementBotTabsProvider.notifier)
        .closeFile(state.files.last.id);
    await tester.pumpAndSettle();
    expect(find.text('Feature Commit'), findsOneWidget);

    await tester.tap(find.text('Open in This Worktree'));
    await tester.pumpAndSettle();
    expect(workbench.selected, ['other']);
    expect(find.text('the worktree'), findsOneWidget);
  });

  testWidgets('a worktree this window does not know says so', (tester) async {
    await open(tester, ManagementReviewView.changes, workspace: 'elsewhere');
    expect(find.text('The worktree could not be read.'), findsOneWidget);
    await tester.tap(find.text('Open in This Worktree'));
    await tester.pumpAndSettle();
    expect(find.text('This worktree could not be opened.'), findsOneWidget);
  });
}
