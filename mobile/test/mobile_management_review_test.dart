import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/app/theme/alera_theme.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_review.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_worker_route.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

const _base = '1111111111111111111111111111111111111111';
const _head = '2222222222222222222222222222222222222222';

class _Client extends Fake implements MobileRuntimeClient {
  final compared = <(String, String?, String)>[];
  final diffs = <(String, MobileGitDiffArea)>[];
  List<MobileWorkspaceGitStatusEntry> status = const [
    .new(relativePath: 'lib/login.dart', status: 'modified', staged: true),
    .new(relativePath: 'notes.md', status: 'added', untracked: true),
  ];

  // The Host can do all of this, and a review offers none of it.
  @override
  bool get supportsWorkspaceGitIntegrate => true;
  @override
  bool get supportsWorkspaceGitCommitActions => true;
  @override
  bool get supportsWorkspaceGitHistoryMutate => true;
  @override
  bool get supportsWorkspaceGitArchive => true;

  @override
  bool get supportsWorkspaceGitPartialStage => true;
  @override
  bool get supportsWorkspaceTextEdit => true;
  @override
  bool get supportsCodexWorkspaceFiles => true;

  @override
  bool get supportsCommittedAiReview => false;
  @override
  bool get supportsWorkingTreeReadingDiff => false;
  @override
  bool get supportsWorkspaceGitFileCompare => false;
  @override
  bool get supportsWorkspaceGitFileHistory => false;
  @override
  bool get supportsWorkspaceGitFullContext => false;
  @override
  bool get supportsWorkspaceGitDiffArea => true;
  @override
  bool get supportsWorkspaceGitCompare => true;
  @override
  bool get supportsWorkspaceGitBranchHistory => false;
  @override
  bool get supportsWorkspaceGitHistoryPaging => false;

  @override
  Future<MobileWorkspaceGitComparison> compareWorkspaceGitCommits({
    required String workspaceId,
    String? baseCommit,
    required String targetCommit,
  }) async {
    compared.add((workspaceId, baseCommit, targetCommit));
    return .new(
      baseCommit: baseCommit,
      targetCommit: targetCommit,
      truncated: false,
      items: const [
        .new(relativePath: 'lib/login.dart', status: 'modified'),
        .new(relativePath: 'lib/session.dart', status: 'added'),
        .new(relativePath: 'test/login_test.dart', status: 'added'),
      ],
    );
  }

  @override
  Future<MobileWorkspaceGitStatus> loadLongWorkspaceGitStatus(
    String workspaceId,
  ) async => .new(items: status, truncated: false);

  @override
  Future<MobileWorkspaceGitHistory> loadWorkspaceGitHistory(
    String workspaceId, {
    int limit = 60,
  }) async => .new(
    branch: 'fix/login',
    checkoutSupported: true,
    refs: const [
      .new(name: 'fix/login', commitId: _head, remote: false),
      .new(name: 'develop', commitId: _base, remote: false),
    ],
    commits: const [
      .new(
        id: _head,
        summary: 'Keep the session after a restart',
        message: 'Keep the session after a restart',
        author: 'Scout',
        timestamp: 1798500000,
        parents: [_base],
      ),
      .new(
        id: _base,
        summary: 'Add the login page',
        message: 'Add the login page',
        author: 'Scout',
        timestamp: 1798400000,
        parents: [],
      ),
    ],
  );

  @override
  Future<MobileWorkspaceFileDiff> diffWorkspaceFileArea({
    required String workspaceId,
    required String relativePath,
    required MobileGitDiffArea area,
    bool fullContext = false,
  }) async {
    diffs.add((relativePath, area));
    return .new(
      relativePath: relativePath,
      patch: '@@ -1 +1 @@\n-old\n+new\n',
      truncated: false,
      area: area.name,
    );
  }

  @override
  Future<List<WorkspaceSummary>> listWorkspaces() async => const [
    .new(
      id: 'docs',
      projectId: 'app',
      name: 'docs',
      path: '/docs',
      instanceId: 'second',
    ),
  ];
}

class _Connection(final MobileRuntimeClient client)
    extends HostConnectionController {
  @override
  Future<MobileRuntimeClient> build(String hostId) async => client;
}

const _target = ManagementReviewTarget(
  workspaceId: 'main',
  workspaceName: 'fix-login',
);

Future<List<String>> _open(
  WidgetTester tester,
  _Client client,
  ManagementReviewView view,
) async {
  tester.view
    ..physicalSize = const Size(400, 820)
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  final opened = <String>[];
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        hostConnectionControllerProvider.overrideWith2(
          (_) => _Connection(client),
        ),
      ],
      child: MaterialApp(
        theme: buildAleraMobileDarkTheme(),
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () => Navigator.of(context).push(
              mobileManagementReviewRoute(
                hostId: 'host',
                client: ManagementAgentClient(
                  (type, payload, _) async => {
                    'state': 'ready',
                    'projectId': 'app',
                    'projectName': 'App',
                    'workspaceId': 'main',
                    'workspaceInstanceId': 'one',
                    'workspaceName': 'fix-login',
                    'branch': 'fix/login',
                    'head': _head,
                    'onBase': false,
                    'base': {'name': 'develop', 'mergeBase': _base},
                    'work': null,
                  },
                ),
                target: _target,
                view: view,
                openWorktree: (review) async {
                  opened.add(review.workspaceId);
                  return true;
                },
              ),
            ),
            child: const Text('the chat'),
          ),
        ),
      ),
    ),
  );
  await tester.tap(find.text('the chat'));
  await tester.pumpAndSettle();
  return opened;
}

void main() {
  testWidgets('the changes of a branch, then back in the chat', (tester) async {
    final client = _Client();
    final opened = await _open(tester, client, .changes);
    expect(find.text('App › fix-login › fix/login'), findsOneWidget);
    expect(client.compared, [('main', _base, _head)]);
    expect(find.text('lib/session.dart'), findsOneWidget);
    // shot: review-phone-changes
    expect(opened, isEmpty);
    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(find.text('the chat'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('what is not committed opens by where it is', (tester) async {
    final client = _Client();
    await _open(tester, client, .changes);
    await tester.tap(find.text('Uncommitted'));
    await tester.pumpAndSettle();
    expect(find.text('Staged'), findsOneWidget);
    expect(find.text('Untracked'), findsOneWidget);
    expect(find.byType(Checkbox), findsNothing);
    await tester.tap(find.text('notes.md'));
    await tester.pumpAndSettle();
    expect(client.diffs.single, ('notes.md', MobileGitDiffArea.untracked));

    final patch = tester.widget<MobileGitPatchView>(
      find.byType(MobileGitPatchView),
    );
    expect(patch.onStageWorkingChange, isNull);
    expect(patch.onEditWorkingFile, isNull);
    expect(patch.onRestoreWorkingChange, isNull);

    client.status = const [];
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('management-review-refresh')));
    await tester.pumpAndSettle();
    expect(find.text('There are no uncommitted changes.'), findsOneWidget);
  });

  testWidgets('the graph changes nothing', (tester) async {
    final opened = await _open(tester, _Client(), .graph);
    expect(find.text('App › fix-login › fix/login'), findsOneWidget);
    expect(
      find.textContaining('Keep the session', findRichText: true),
      findsOneWidget,
    );
    // shot: review-phone-graph
    expect(find.byTooltip('Manage Git tags'), findsNothing);
    await tester.tap(find.byTooltip('Git commit actions').first);
    await tester.pumpAndSettle();
    expect(find.text('Changes in this commit'), findsOneWidget);
    for (final change in [
      'Checkout commit (Detached HEAD)',
      'Cherry-pick into current branch',
      'Revert commit',
      'Create branch at commit',
      'Reset to this commit',
      'Export archive',
    ]) {
      expect(find.text(change), findsNothing, reason: change);
    }
    await tester.tapAt(const Offset(5, 5));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('management-review-open')));
    expect(opened, ['main']);
  });

  test('only the worktree that was looked at is opened', () async {
    ManagementReview review(String instance) =>
        .new(state: .ready, workspaceId: 'docs', workspaceInstanceId: instance);
    final found = await findMobileWorktree(_Client(), review('second'));
    expect(found?.workspace.id, 'docs');
    expect(found?.tab, isNull);
    expect(await findMobileWorktree(_Client(), review('first')), isNull);
  });
}
