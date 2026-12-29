import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/theme/alera_web_theme.dart';
import 'package:alera_web/src/features/management/application/open_chats.dart';
import 'package:alera_web/src/features/management/presentation/chat_tabs.dart';
import 'package:alera_web/src/features/management/presentation/management_review_tab.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_layout.dart';
import 'package:alera_web/src/features/workbench/presentation/commit_row.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'workbench_tabs_fixture.dart' show TabsClient;

final String _base = '1' * 40;
final String _head = '2' * 40;

class _Client() extends TabsClient {
  this : super([]);

  final compared = <(String, String?, String)>[];

  // The Host can do all of this, and a review offers none of it.
  @override
  bool get supportsWorkspaceGitCommitActions => true;
  @override
  bool get supportsWorkspaceGitHistoryMutate => true;
  @override
  bool get supportsWorkspaceGitPartialStage => true;
  @override
  bool get supportsWorkspaceGitDiffArea => true;
  @override
  bool get supportsWorkspaceSidebarParity => false;
  @override
  Set<String> get runtimeCapabilities => const {};
  @override
  Stream<MobileRuntimeEvent> get events => const .empty();

  @override
  Future<List<ProjectSummary>> listProjects() async => const [];

  @override
  Future<List<WorkspaceSummary>> listWorkspaces() async => const [
    .new(
      id: 'fix',
      projectId: 'app',
      name: 'fix-login',
      path: '/fix',
      instanceId: 'one',
    ),
  ];

  @override
  Future<MobileWorkspaceGitComparison> compareWorkspaceGitBranchCommits({
    required String workspaceId,
    String? baseCommit,
    required String targetCommit,
  }) async {
    compared.add((workspaceId, baseCommit, targetCommit));
    return .new(
      baseCommit: baseCommit,
      targetCommit: targetCommit,
      items: const [
        .new(relativePath: 'lib/login.dart', status: 'modified'),
        .new(relativePath: 'lib/session.dart', status: 'added'),
      ],
      truncated: false,
    );
  }

  @override
  Future<MobileWorkspaceGitRevisionPatch> loadWorkspaceGitBranchRevisionPatch({
    required String workspaceId,
    String? baseCommit,
    required String targetCommit,
    required String relativePath,
    bool fullContext = false,
  }) async => .new(
    baseCommit: baseCommit,
    targetCommit: targetCommit,
    relativePath: relativePath,
    patch:
        '@@ -1,3 +1,3 @@\n void login() {\n-  forget();\n+  remember();\n }\n',
    truncated: false,
  );

  @override
  Future<MobileWorkspaceGitStatus> loadLongWorkspaceGitStatus(
    String workspaceId,
  ) async => const .new(
    items: [.new(relativePath: 'notes.md', status: 'modified', unstaged: true)],
    truncated: false,
  );

  @override
  Future<MobileWorkspaceFileDiff> diffWorkspaceFileArea({
    required String workspaceId,
    required String relativePath,
    required MobileGitDiffArea area,
    bool fullContext = false,
  }) async => .new(
    relativePath: relativePath,
    patch: '@@ -1 +1 @@\n-old\n+new\n',
    truncated: false,
    area: area.name,
  );

  @override
  Future<MobileWorkspaceGitHistory> loadWorkspaceGitHistoryPage(
    String workspaceId, {
    required MobileGitBranchScope scope,
    MobileGitSelectedBranch? selectedBranch,
    MobileGitHistoryCursor? cursor,
    int limit = 60,
  }) async => .new(
    branch: 'fix/login',
    branchScope: scope.wireName,
    paged: true,
    refs: [
      .new(name: 'fix/login', commitId: _head, remote: false),
      .new(name: 'develop', commitId: _base, remote: false),
    ],
    commits: [
      .new(
        id: _head,
        parents: [_base],
        summary: 'Keep the session after a restart',
        message: 'Keep the session after a restart',
        author: 'Scout',
        timestamp: 1798500000,
      ),
      .new(
        id: _base,
        parents: const [],
        summary: 'Add the login page',
        message: 'Add the login page',
        author: 'Scout',
        timestamp: 1798400000,
      ),
    ],
    truncated: false,
  );

  @override
  bool get supportsWorkspaceGitSync => false;
}

class _Connection(final MobileRuntimeClient client) extends HostConnection {
  @override
  Future<MobileRuntimeClient> build(String runtimeId) async => client;
}

class _Layouts implements WorkbenchLayoutStore {
  @override
  String? read() => null;
  @override
  void write(String layout) {}
}

ManagementAgentClient _chat({String instance = 'one'}) => .new(
  (type, payload, _) async => {
    'state': 'ready',
    'projectId': 'app',
    'projectName': 'App',
    'workspaceId': 'fix',
    'workspaceInstanceId': instance,
    'workspaceName': 'fix-login',
    'branch': 'fix/login',
    'head': _head,
    'onBase': false,
    'base': {'name': 'develop', 'mergeBase': _base},
    'work': null,
  },
);

class _Page {
  final client = _Client();
  final opened = <String>[];
  late OpenChats chats;
  late ProviderContainer container;

  Future<void> pump(WidgetTester tester) async {
    tester.view
      ..physicalSize = const Size(1200, 800)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final container = ProviderContainer(
      overrides: [
        hostConnectionProvider.overrideWith2((_) => _Connection(client)),
        workbenchLayoutStoreProvider.overrideWithValue(_Layouts()),
      ],
    );
    this.container = container;
    chats = container.read(openChatsProvider('runtime').notifier);
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: MaterialApp(
          theme: buildAleraWebTheme(),
          home: Scaffold(
            body: Column(
              crossAxisAlignment: .stretch,
              children: [
                const Align(
                  alignment: .centerLeft,
                  child: ChatTab(runtimeId: 'runtime'),
                ),
                Expanded(
                  child: Consumer(
                    builder: (_, ref, _) {
                      final tabs = ref.watch(openChatsProvider('runtime'));
                      return tabs.files
                              .where((file) => file.id == tabs.fileId)
                              .firstOrNull
                              ?.view ??
                          const Text('the chat');
                    },
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  Future<void> open(
    WidgetTester tester,
    ManagementReviewView view, {
    String instance = 'one',
  }) async {
    chats.openFile(
      managementReviewTab(
        runtimeId: 'runtime',
        client: _chat(instance: instance),
        target: const .new(workspaceId: 'fix', workspaceName: 'fix-login'),
        view: view,
        openWorkspace: opened.add,
      ),
    );
    await tester.pumpAndSettle();
  }
}

const _place = 'App › fix-login › fix/login';

/// Leaves the page at the end, which has to stop everything it started.
void _testPage(
  String name,
  Future<void> Function(WidgetTester tester, _Page page) body,
) => testWidgets(name, (tester) async {
  final page = _Page();
  await page.pump(tester);
  await body(tester, page);
  await tester.pumpWidget(const SizedBox());
  page.container.dispose();
  await tester.pump(const Duration(seconds: 10));
});

void main() {
  _testPage('the changes of a branch open beside the chat', (
    tester,
    page,
  ) async {
    await page.open(tester, .changes);
    expect(find.text(_place), findsOneWidget);
    expect(page.client.compared, [('fix', _base, _head)]);
    expect(find.text('session.dart'), findsOneWidget);
    expect(find.textContaining('remember', findRichText: true), findsWidgets);
    // shot: review-web-changes
    // Both belong to the worktree itself.
    expect(find.text('Update Comparison'), findsNothing);
    expect(find.byTooltip('Open File'), findsNothing);
    expect(page.opened, isEmpty);

    await tester.tap(find.byTooltip('Close Tab'));
    await tester.pumpAndSettle();
    expect(find.text('the chat'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  _testPage('what is not committed cannot be staged', (tester, page) async {
    await page.open(tester, .changes);
    await tester.tap(find.text('Uncommitted'));
    await tester.pumpAndSettle();
    expect(find.text('notes.md'), findsWidgets);
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer(location: Offset.zero);
    await mouse.moveTo(tester.getCenter(find.text('notes.md').first));
    await tester.pumpAndSettle();
    for (final action in ['Stage', 'Discard', 'Stage All', 'Discard All']) {
      expect(find.byTooltip(action), findsNothing, reason: action);
    }
    await tester.tap(
      find.textContaining('new', findRichText: true).last,
      buttons: kSecondaryButton,
      warnIfMissed: false,
    );
    await tester.pumpAndSettle();
    expect(find.text('Stage This Change'), findsNothing);
  });

  _testPage('the graph changes nothing and shows a commit beside it', (
    tester,
    page,
  ) async {
    await page.open(tester, .graph);
    expect(find.byType(CommitRow), findsNWidgets(2));
    // shot: review-web-graph
    await tester.tap(find.byType(CommitRow).first, buttons: kSecondaryButton);
    await tester.pumpAndSettle();
    expect(find.text('Copy Commit ID'), findsOneWidget);
    for (final change in [
      'Create Branch Here',
      'Cherry-Pick',
      'Revert Commit',
      'Reset Branch to Here',
    ]) {
      expect(find.text(change), findsNothing, reason: change);
    }
    await tester.tapAt(const Offset(1190, 790));
    await tester.pumpAndSettle();
    await tester.tap(find.byType(CommitRow).first);
    await tester.pumpAndSettle();
    expect(find.text('Commit 2222222'), findsOneWidget);
    expect(find.text(_place), findsOneWidget);
    expect(find.byTooltip('Close Tab'), findsNWidgets(2));
  });

  for (final (instance, opened) in [
    ('one', ['fix']),
    ('before', <String>[]),
  ]) {
    _testPage('the worktree of $instance opens: $opened', (tester, page) async {
      await page.open(tester, .graph, instance: instance);
      await tester.tap(find.byKey(const Key('management-review-open')));
      await tester.pumpAndSettle();
      expect(page.opened, opened);
    });
  }
}
