import 'dart:async';
import 'dart:collection';

import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_compare_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_graph_gutter.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_changed_file_status_filter.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_diff_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_history_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_revision_patch_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show RenderParagraph;
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

const _base = '1111111111111111111111111111111111111111';
const _target = '2222222222222222222222222222222222222222';
const _files = [
  MobileWorkspaceGitChangedFile(relativePath: 'src/a.dart', status: 'modified'),
  MobileWorkspaceGitChangedFile(relativePath: 'src/b.dart', status: 'modified'),
  MobileWorkspaceGitChangedFile(
    relativePath: 'src/c.dart',
    oldPath: 'src/old.dart',
    status: 'renamed',
  ),
];

class _CountedChangedFiles extends ListBase<MobileWorkspaceGitChangedFile> {
  _CountedChangedFiles(this.rows);
  final List<MobileWorkspaceGitChangedFile> rows;
  int reads = 0;
  @override
  int get length => rows.length;
  @override
  set length(int value) => throw UnsupportedError('immutable');
  @override
  MobileWorkspaceGitChangedFile operator [](int index) {
    reads++;
    return rows[index];
  }

  @override
  void operator []=(int index, MobileWorkspaceGitChangedFile value) =>
      throw UnsupportedError('immutable');
}

class _GitClient implements MobileRuntimeClient {
  List<MobileWorkspaceGitChangedFile> comparisonFiles = _files;
  final historyLimits = <int>[];
  MobileWorkspaceGitHistory? customHistory;
  Completer<MobileWorkspaceGitHistory>? deferredInitialHistory;
  final patchRequests = <(String, String?, String, String)>[];
  final pending = <String, Completer<MobileWorkspaceGitRevisionPatch>>{};
  bool deferPatches = false;
  bool fullContextSupported = false;
  bool aiReviewSupported = false;
  final aiSelections = <MobileCommittedAiReviewSelection>[];
  bool branchHistorySupported = false;
  bool pagingSupported = false;
  bool historySnapshots = false;
  bool historyChanged = false;
  final snapshotRequests = <int>[];
  bool deferNextPage = false;
  Completer<MobileWorkspaceGitHistory>? pendingPage;
  final pageRequests = <(MobileGitBranchScope, String?, bool?, int?, int)>[];
  bool deferBranchHistory = false;
  final branchScopes = <MobileGitBranchScope>[];
  final pendingHistories =
      <MobileGitBranchScope, Completer<MobileWorkspaceGitHistory>>{};
  final branchComparisons = <(String?, String)>[];
  final branchPatches = <(String, bool)>[];
  bool truncateFullContext = false;
  final fullRequests = <(String, String?, String?, String)>[];
  int compareCalls = 0;

  @override
  bool get supportsWorkspaceGitBranchHistory => branchHistorySupported;

  @override
  bool get supportsWorkspaceGitFileHistory => false;
  @override
  bool get supportsWorkspaceGitFileCompare => false;
  @override
  bool get supportsWorkspaceGitFileLatest => false;
  @override
  bool get supportsWorkspaceGitBlame => false;

  @override
  bool get supportsWorkspaceGitHistoryPaging => pagingSupported;
  @override
  bool get supportsWorkspaceGitIntegrate => false;
  final tagHistoryRequests = <MobileGitSelectedTag>[];
  final tagCompareRequests = <MobileGitSelectedTag>[];
  final tagPatchRequests = <MobileGitSelectedTag>[];

  @override
  Future<MobileWorkspaceGitHistory> loadWorkspaceGitTagHistoryPage(
    String workspaceId, {
    required MobileGitSelectedTag tag,
    MobileGitHistoryCursor? cursor,
    int limit = 60,
  }) async {
    tagHistoryRequests.add(tag);
    return MobileWorkspaceGitHistory(
      branch: 'main',
      branchScope: 'all',
      selectedTag: tag,
      paged: true,
      truncated: false,
      refs: [
        MobileWorkspaceGitRef(
          name: 'tag: ${tag.name}',
          commitId: tag.commitOid,
          remote: false,
        ),
      ],
      commits: const [
        MobileWorkspaceGitCommit(
          id: _target,
          summary: 'Tagged release',
          message: 'Release',
          author: 'Alice',
          timestamp: 10,
          parents: [_base],
        ),
        MobileWorkspaceGitCommit(
          id: _base,
          summary: 'Prior tagged history',
          message: 'Base',
          author: 'Bob',
          timestamp: 1,
          parents: [],
        ),
      ],
    );
  }

  @override
  Future<MobileWorkspaceGitComparison> compareWorkspaceGitTagCommits({
    required String workspaceId,
    required MobileGitSelectedTag tag,
    String? baseCommit,
    required String targetCommit,
  }) async {
    tagCompareRequests.add(tag);
    return MobileWorkspaceGitComparison(
      baseCommit: baseCommit,
      targetCommit: targetCommit,
      items: _files,
      truncated: false,
      selectedTag: tag,
    );
  }

  @override
  Future<MobileWorkspaceGitRevisionPatch> loadWorkspaceGitTagRevisionPatch({
    required String workspaceId,
    required MobileGitSelectedTag tag,
    String? baseCommit,
    required String targetCommit,
    required String relativePath,
    bool fullContext = false,
  }) async {
    tagPatchRequests.add(tag);
    return MobileWorkspaceGitRevisionPatch(
      baseCommit: baseCommit,
      targetCommit: targetCommit,
      relativePath: relativePath,
      patch: '@@ -1 +1 @@\n-old\n+tagged change\n',
      truncated: false,
      fullContext: fullContext,
      selectedTag: tag,
    );
  }

  MobileWorkspaceGitHistory pagedHistory(
    MobileGitBranchScope scope,
    MobileGitSelectedBranch? selected,
    int offset,
    int limit,
  ) {
    const total = 165;
    final end = (offset + limit).clamp(0, total);
    return MobileWorkspaceGitHistory(
      branch: 'main',
      branchScope: scope.wireName,
      selectedBranch: selected,
      paged: true,
      truncated: end < total,
      nextCursor: end < total
          ? MobileGitHistoryCursor(offset: end, fingerprint: 'a' * 64)
          : null,
      snapshot: historySnapshots && end > 0
          ? MobileGitHistorySnapshot(
              count: end,
              rootsFingerprint: 'b' * 64,
              fingerprint: 'c' * 64,
            )
          : null,
      refs: selected == null
          ? const [
              MobileWorkspaceGitRef(
                name: 'feature/topic',
                commitId: 'c0',
                remote: false,
                favorite: true,
              ),
              MobileWorkspaceGitRef(
                name: 'origin/topic',
                commitId: 'c0',
                remote: true,
              ),
            ]
          : [
              MobileWorkspaceGitRef(
                name: selected.name,
                commitId: 'c0',
                remote: selected.remote,
              ),
            ],
      commits: [
        for (var index = offset; index < end; index++)
          MobileWorkspaceGitCommit(
            id: 'c$index',
            summary: 'Commit $index',
            message: 'Commit $index',
            author: 'Test',
            timestamp: total - index,
            parents: index + 1 < total ? ['c${index + 1}'] : [],
          ),
      ],
    );
  }

  @override
  Future<MobileWorkspaceGitHistory> loadWorkspaceGitHistoryPage(
    String workspaceId, {
    required MobileGitBranchScope scope,
    MobileGitSelectedBranch? selectedBranch,
    MobileGitHistoryCursor? cursor,
    int limit = 60,
  }) async {
    pageRequests.add((
      scope,
      selectedBranch?.name,
      selectedBranch?.remote,
      cursor?.offset,
      limit,
    ));
    if (cursor != null && deferNextPage) {
      return (pendingPage = Completer<MobileWorkspaceGitHistory>()).future;
    }
    return pagedHistory(scope, selectedBranch, cursor?.offset ?? 0, limit);
  }

  @override
  Future<MobileWorkspaceGitHistory> refreshWorkspaceGitHistorySnapshot(
    String workspaceId, {
    required MobileWorkspaceGitHistory previous,
    int limit = 60,
  }) async {
    snapshotRequests.add(previous.commits.length);
    if (historyChanged) {
      return pagedHistory(
        MobileGitBranchScope.values.byName(previous.branchScope),
        previous.selectedBranch,
        0,
        limit,
      );
    }
    return confirmMobileGitHistorySnapshot(
      previous,
      MobileWorkspaceGitHistory(
        branch: previous.branch,
        branchScope: previous.branchScope,
        commits: const [],
        refs: previous.refs,
        paged: true,
        truncated: previous.truncated,
        selectedBranch: previous.selectedBranch,
        selectedTag: previous.selectedTag,
        snapshot: previous.snapshot,
        nextCursor: previous.nextCursor,
        unchanged: true,
      ),
    );
  }

  MobileWorkspaceGitHistory scopedHistory(MobileGitBranchScope scope) =>
      MobileWorkspaceGitHistory(
        branch: 'main',
        branchScope: scope.wireName,
        commits: const [
          MobileWorkspaceGitCommit(
            id: _target,
            summary: 'Branch commit',
            message: 'Divergent change',
            author: 'Alice',
            timestamp: 10,
            parents: [_base],
          ),
          MobileWorkspaceGitCommit(
            id: _base,
            summary: 'Common ancestor',
            message: 'Base',
            author: 'Bob',
            timestamp: 1,
            parents: [],
          ),
        ],
        refs: [
          MobileWorkspaceGitRef(
            name: scope == MobileGitBranchScope.remote
                ? 'origin/topic'
                : 'feature/topic',
            commitId: _target,
            remote: scope == MobileGitBranchScope.remote,
            favorite: scope == MobileGitBranchScope.favorites,
          ),
        ],
        truncated: false,
      );

  @override
  Future<MobileWorkspaceGitHistory> loadWorkspaceGitBranchHistory(
    String workspaceId, {
    required MobileGitBranchScope scope,
    int limit = 60,
  }) async {
    branchScopes.add(scope);
    if (deferBranchHistory) {
      return (pendingHistories[scope] = Completer<MobileWorkspaceGitHistory>())
          .future;
    }
    return scopedHistory(scope);
  }

  @override
  Future<MobileWorkspaceGitComparison> compareWorkspaceGitBranchCommits({
    required String workspaceId,
    String? baseCommit,
    required String targetCommit,
  }) async {
    branchComparisons.add((baseCommit, targetCommit));
    return MobileWorkspaceGitComparison(
      baseCommit: baseCommit,
      targetCommit: targetCommit,
      items: _files,
      truncated: false,
      includeBranches: true,
    );
  }

  @override
  Future<MobileWorkspaceGitRevisionPatch> loadWorkspaceGitBranchRevisionPatch({
    required String workspaceId,
    String? baseCommit,
    required String targetCommit,
    required String relativePath,
    bool fullContext = false,
  }) async {
    branchPatches.add((relativePath, fullContext));
    return MobileWorkspaceGitRevisionPatch(
      baseCommit: baseCommit,
      targetCommit: targetCommit,
      relativePath: relativePath,
      patch: '@@ -1,2 +1,2 @@\n before\n-old\n+new',
      truncated: false,
      includeBranches: true,
      fullContext: fullContext,
    );
  }

  @override
  bool get supportsWorkspaceGitCompare => true;

  @override
  bool get supportsWorkspaceGitFullContext => fullContextSupported;
  @override
  bool get supportsCommittedAiReview => aiReviewSupported;
  @override
  bool get supportsWorkingTreeReadingDiff => false;
  @override
  bool get supportsWorkspaceGitPartialStage => false;
  @override
  bool get supportsWorkspaceTextEdit => false;

  @override
  Future<MobileCommittedAiReviewPreparation> prepareCommittedAiReview(
    MobileCommittedAiReviewSelection selection,
  ) async {
    aiSelections.add(selection);
    return MobileCommittedAiReviewPreparation.parse({
      ...selection.toPayload(),
      'instanceId': 'instance',
      'selectedTag': selection.selectedTag?.toJson(),
      'diffSha256': 'a' * 64,
      'reviewToken': 'b' * 64,
      'rawBytes': 2048,
      'fileCount': selection.relativePath == null ? 3 : 1,
      'chunkCount': 1,
      'skippedChunks': 0,
      'agent': 'claude',
      'model': 'sonnet',
      'reasoning': null,
      'timeoutSeconds': 120,
    }, selection);
  }

  @override
  Future<MobileWorkspaceFileDiff> diffWorkspaceFile({
    required String workspaceId,
    required String relativePath,
  }) async => MobileWorkspaceFileDiff(
    relativePath: relativePath,
    patch: '@@ -2 +2 @@\n-old\n+new',
    truncated: false,
  );

  @override
  Future<MobileWorkspaceFileDiff> diffWorkspaceFileFullContext({
    required String workspaceId,
    required String relativePath,
  }) async {
    fullRequests.add((workspaceId, null, null, relativePath));
    return MobileWorkspaceFileDiff(
      relativePath: relativePath,
      patch: '@@ -1,3 +1,3 @@\n first\n-old\n+new\n last',
      truncated: truncateFullContext,
      fullContext: true,
    );
  }

  @override
  Future<MobileWorkspaceGitRevisionPatch> loadWorkspaceGitRevisionFullContext({
    required String workspaceId,
    String? baseCommit,
    required String targetCommit,
    required String relativePath,
  }) async {
    fullRequests.add((workspaceId, baseCommit, targetCommit, relativePath));
    return MobileWorkspaceGitRevisionPatch(
      baseCommit: baseCommit,
      targetCommit: targetCommit,
      relativePath: relativePath,
      patch: '@@ -1,3 +1,3 @@\n first\n-old\n+new\n last',
      truncated: truncateFullContext,
      fullContext: true,
    );
  }

  @override
  Future<MobileWorkspaceGitHistory> loadWorkspaceGitHistory(
    String workspaceId, {
    int limit = 60,
  }) async {
    historyLimits.add(limit);
    if (deferredInitialHistory case final pending?) return pending.future;
    if (customHistory case final history?) return history;
    return const MobileWorkspaceGitHistory(
      branch: 'main',
      commits: [
        MobileWorkspaceGitCommit(
          id: _target,
          summary: 'Improve runtime',
          message: '修復終端機',
          author: 'Alice',
          timestamp: 10,
          parents: [_base],
        ),
        MobileWorkspaceGitCommit(
          id: _base,
          summary: 'Update graph',
          message: 'branch graph',
          author: 'Bob',
          timestamp: 1,
          parents: [],
        ),
      ],
    );
  }

  @override
  Future<MobileWorkspaceGitComparison> compareWorkspaceGitCommits({
    required String workspaceId,
    String? baseCommit,
    required String targetCommit,
  }) async {
    compareCalls++;
    return MobileWorkspaceGitComparison(
      baseCommit: baseCommit,
      targetCommit: targetCommit,
      items: comparisonFiles,
      truncated: true,
    );
  }

  MobileWorkspaceGitRevisionPatch patch(String path) =>
      MobileWorkspaceGitRevisionPatch(
        baseCommit: _base,
        targetCommit: _target,
        relativePath: path,
        patch: '@@ -1 +1 @@\n-old\n+patch for $path\n',
        truncated: false,
      );

  @override
  Future<MobileWorkspaceGitRevisionPatch> loadWorkspaceGitRevisionPatch({
    required String workspaceId,
    String? baseCommit,
    required String targetCommit,
    required String relativePath,
  }) async {
    patchRequests.add((workspaceId, baseCommit, targetCommit, relativePath));
    if (!deferPatches) return patch(relativePath);
    return (pending[relativePath] =
            Completer<MobileWorkspaceGitRevisionPatch>())
        .future;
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

Future<void> _mount(
  WidgetTester tester,
  _GitClient client,
  Widget screen, {
  Size viewport = const Size(390, 844),
  TextScaler? textScaler,
}) async {
  tester.view.physicalSize = viewport;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        hostConnectionControllerProvider.overrideWith2(
          (_) => _Connection(client),
        ),
      ],
      child: MaterialApp(
        home: screen,
        builder: textScaler == null
            ? null
            : (context, child) => MediaQuery(
                data: MediaQuery.of(context).copyWith(textScaler: textScaler),
                child: child!,
              ),
      ),
    ),
  );
  await tester.pump();
  await tester.pump();
}

void main() {
  for (final (width, scale) in [(390.0, 1.0), (320.0, 1.65)]) {
    testWidgets('Graph commit text stays in its row at $width dp x$scale', (
      tester,
    ) async {
      final subject = width == 390
          ? 'Keep the graph readable when a long commit subject wraps on mobile'
          : '修正手機提交紀錄畫面 🙂 讓較長的中文標題也能換行顯示';
      final author = width == 390
          ? 'Fixture author with a very long display name'
          : '測試作者 🙂 長名稱';
      const initialDateSeconds = 1797690000;
      const sibling = '3333333333333333333333333333333333333333';
      final client = _GitClient()
        ..customHistory = MobileWorkspaceGitHistory(
          branch: 'main',
          refs: const [
            MobileWorkspaceGitRef(
              name: 'feature/graph-display-fixture',
              commitId: _target,
              remote: false,
            ),
          ],
          commits: [
            MobileWorkspaceGitCommit(
              id: _target,
              summary: subject,
              message: subject,
              author: author,
              timestamp: initialDateSeconds,
              parents: [_base, sibling],
            ),
            const MobileWorkspaceGitCommit(
              id: _base,
              summary: 'Next row',
              message: 'Next row',
              author: 'Other author',
              timestamp: 0,
              parents: [],
            ),
            const MobileWorkspaceGitCommit(
              id: sibling,
              summary: 'Third row',
              message: 'Third row',
              author: 'Other author',
              timestamp: 0,
              parents: [],
            ),
          ],
        );
      await _mount(
        tester,
        client,
        const WorkspaceGitHistoryScreen(
          hostId: 'host-layout',
          workspaceId: 'ws-layout',
          workspaceName: 'Main',
        ),
        viewport: Size(width, 950),
        textScaler: TextScaler.linear(scale),
      );
      await tester.pumpAndSettle();

      final row = find.byKey(const ValueKey('graph-$_target'));
      final nextRow = find.byKey(const ValueKey('graph-$_base'));
      Finder within(Finder matching) =>
          find.descendant(of: row, matching: matching);
      final subjectWidget = within(find.text(subject));
      final subjectRect = tester.getRect(subjectWidget);
      final identityRect = tester.getRect(
        within(find.textContaining('22222222 · $author')),
      );
      final refRect = tester.getRect(
        within(find.text('feature/graph-display-fixture')),
      );
      final gutterRect = tester.getRect(
        within(find.byType(MobileGitGraphGutter)),
      );
      expect(refRect.bottom, lessThanOrEqualTo(subjectRect.top));
      expect(subjectRect.bottom, lessThanOrEqualTo(identityRect.top));
      final date = DateTime.fromMillisecondsSinceEpoch(
        initialDateSeconds * 1000,
      ).toLocal();
      final context = tester.element(subjectWidget);
      final dateFinder = within(
        find.textContaining(
          MaterialLocalizations.of(context).formatCompactDate(date),
        ),
      );
      final dateRect = tester.getRect(dateFinder);
      final rowRect = tester.getRect(row);
      final nextRect = tester.getRect(nextRow);
      expect(identityRect.bottom, lessThanOrEqualTo(dateRect.top));
      expect(dateRect.bottom, lessThanOrEqualTo(rowRect.bottom));
      expect(rowRect.bottom, lessThanOrEqualTo(nextRect.top));
      expect(gutterRect.top, rowRect.top);
      expect(gutterRect.bottom, rowRect.bottom);
      expect(gutterRect.right, lessThanOrEqualTo(subjectRect.left));
      expect(rowRect.height, nextRect.height);
      final paragraph = tester.renderObject<RenderParagraph>(subjectWidget);
      final visibleSubjectBoxes = paragraph.getBoxesForSelection(
        TextSelection(baseOffset: 0, extentOffset: subject.length),
      );
      expect(visibleSubjectBoxes, isNotEmpty);
      for (final box in visibleSubjectBoxes) {
        expect(box.top, greaterThanOrEqualTo(-1));
        expect(box.bottom, lessThanOrEqualTo(subjectRect.height + 1));
      }
      final menu = within(find.byTooltip('Git commit actions'));
      expect(rowRect.contains(tester.getCenter(menu)), isTrue);
      await tester.tap(menu);
      await tester.pumpAndSettle();
      expect(find.text('Commit details'), findsOneWidget);
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets(
    'History remount restores search, graph zoom and lane for the exact tab',
    (tester) async {
      MobileWorkspaceGitCommit row(String id, List<String> parents) =>
          MobileWorkspaceGitCommit(
            id: id,
            summary: id,
            message: id,
            author: 'Test',
            timestamp: 0,
            parents: parents,
          );
      final client = _GitClient()
        ..customHistory = MobileWorkspaceGitHistory(
          branch: 'main',
          commits: [
            row('merge', List.generate(15, (i) => 'branch-$i')),
            for (var i = 0; i < 15; i++) row('branch-$i', []),
          ],
        );
      final selectedTab = ValueNotifier('tab-a');
      addTearDown(selectedTab.dispose);
      await _mount(
        tester,
        client,
        ValueListenableBuilder<String>(
          valueListenable: selectedTab,
          builder: (_, tab, child) => WorkspaceGitHistoryScreen(
            key: ValueKey(tab),
            visitScope: tab,
            hostId: 'host',
            workspaceId: 'ws',
            workspaceName: 'Main',
          ),
        ),
      );
      tester.view.physicalSize = const Size(320, 740);
      await tester.pumpAndSettle();
      MobileGitGraphGutter graph() => tester.widget<MobileGitGraphGutter>(
        find.byType(MobileGitGraphGutter).first,
      );
      String query() =>
          tester.widget<TextField>(find.byType(TextField)).controller!.text;
      await tester.tap(find.byTooltip('Zoom in graph'));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Next graph lanes'));
      await tester.pumpAndSettle();
      final spacing = graph().spacing;
      final lane = graph().firstLane;
      expect(spacing, greaterThan(MobileGitGraphGutter.laneWidth));
      expect(lane, greaterThan(0));
      await tester.enterText(find.byType(TextField), 'branch-2');
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Show commit list'));
      await tester.pumpAndSettle();
      selectedTab.value = 'tab-b';
      await tester.pumpAndSettle();
      expect(query(), isEmpty);
      expect(graph().spacing, MobileGitGraphGutter.laneWidth);
      expect(graph().firstLane, 0);
      selectedTab.value = 'tab-a';
      await tester.pumpAndSettle();
      expect(query(), 'branch-2');
      expect(find.byTooltip('Show Git Graph'), findsOneWidget);
      expect(find.byType(MobileGitGraphGutter), findsNothing);
      await tester.enterText(find.byType(TextField), '');
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Show Git Graph'));
      await tester.pumpAndSettle();
      expect(graph().spacing, spacing);
      expect(graph().firstLane, lane);
      expect(client.historyLimits, [60, 60, 60]);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'warm history revisit paints commits before Host reply and gates stale actions',
    (tester) async {
      final client = _GitClient();
      const screen = WorkspaceGitHistoryScreen(
        hostId: 'host',
        workspaceId: 'ws',
        workspaceName: 'Test',
      );
      await _mount(tester, client, screen);
      await tester.pumpAndSettle();
      expect(find.text('Improve runtime'), findsOneWidget);
      final originalRow = tester
          .widget<MobileGitGraphGutter>(find.byType(MobileGitGraphGutter).first)
          .row;
      final original = await client.loadWorkspaceGitHistory('ws');
      client.deferredInitialHistory = Completer<MobileWorkspaceGitHistory>();
      final navigator = tester.state<NavigatorState>(find.byType(Navigator));
      unawaited(
        navigator.push<void>(
          MaterialPageRoute(
            builder: (_) => const WorkspaceGitHistoryScreen(
              key: ValueKey('warm-history-revisit'),
              hostId: 'host',
              workspaceId: 'ws',
              workspaceName: 'Test',
            ),
          ),
        ),
      );
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      Finder inRevisit(Finder finder) => find.descendant(
        of: find.byKey(const ValueKey('warm-history-revisit')),
        matching: finder,
      );
      expect(inRevisit(find.text('Improve runtime')), findsOneWidget);
      expect(
        tester
            .widget<MobileGitGraphGutter>(
              inRevisit(find.byType(MobileGitGraphGutter)).first,
            )
            .row,
        same(originalRow),
      );
      expect(find.textContaining('Showing previous history'), findsOneWidget);
      expect(inRevisit(find.byTooltip('Git commit actions')), findsNothing);
      client.deferredInitialHistory!.complete(original);
      await tester.pumpAndSettle();
      expect(
        tester
            .widget<MobileGitGraphGutter>(
              inRevisit(find.byType(MobileGitGraphGutter)).first,
            )
            .row,
        same(originalRow),
      );
      expect(find.textContaining('Showing previous history'), findsNothing);
      expect(find.text('Improve runtime'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'tag history keeps the exact selected tag through changed files and diff',
    (tester) async {
      final client = _GitClient()
        ..branchHistorySupported = true
        ..pagingSupported = true;
      const tag = MobileGitSelectedTag(
        name: 'v1',
        objectOid: '3333333333333333333333333333333333333333',
        commitOid: _target,
      );
      await _mount(
        tester,
        client,
        const WorkspaceGitHistoryScreen(
          hostId: 'host',
          workspaceId: 'ws',
          workspaceName: 'v1',
          initialScope: MobileGitBranchScope.all,
          initialTag: tag,
        ),
      );
      await tester.pumpAndSettle();
      expect(client.tagHistoryRequests.single.matches(tag), isTrue);
      expect(find.text('Tagged release'), findsOneWidget);
      expect(find.text('Tag: v1 · 1 refs · 2 commits'), findsOneWidget);
      await tester.tap(find.text('Tagged release'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Changes'));
      await tester.pumpAndSettle();
      expect(client.tagCompareRequests.single.matches(tag), isTrue);
      await tester.tap(find.text('src/a.dart'));
      await tester.pumpAndSettle();
      expect(client.tagPatchRequests.single.matches(tag), isTrue);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'paged history appends rows lazily without replacing current scope',
    (tester) async {
      final client = _GitClient()
        ..branchHistorySupported = true
        ..pagingSupported = true
        ..historySnapshots = true;
      await _mount(
        tester,
        client,
        const WorkspaceGitHistoryScreen(
          hostId: 'host',
          workspaceId: 'ws',
          workspaceName: 'Main',
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('Branch: main · latest 60 commits'), findsOneWidget);
      expect(find.byType(MobileGitGraphGutter).evaluate().length, lessThan(60));
      // User scrolling now requests the next page before its footer.
      await tester.scrollUntilVisible(
        find.text('Commit 60').hitTestable(),
        500,
        scrollable: find.byType(Scrollable).first,
        maxScrolls: 100,
      );
      await tester.pumpAndSettle();
      expect(client.pageRequests.last, (
        MobileGitBranchScope.head,
        null,
        null,
        60,
        100,
      ));
      await tester.scrollUntilVisible(
        find.text('Commit 100').hitTestable(),
        500,
        scrollable: find.byType(Scrollable).first,
        maxScrolls: 100,
      );
      expect(find.text('Commit 100'), findsOneWidget);
      final beforeRefresh = client.pageRequests.length;
      await tester.tap(find.byTooltip('Refresh Git History'));
      await tester.pumpAndSettle();
      expect(client.snapshotRequests, [160]);
      expect(client.pageRequests.length, beforeRefresh);
      expect(find.text('Commit 100'), findsOneWidget);
      // User scrolling now requests the next page before its footer.
      await tester.scrollUntilVisible(
        find.text('Commit 160').hitTestable(),
        500,
        scrollable: find.byType(Scrollable).first,
        maxScrolls: 100,
      );
      await tester.pumpAndSettle();
      expect(client.pageRequests.last, (
        MobileGitBranchScope.head,
        null,
        null,
        160,
        100,
      ));
      await tester.scrollUntilVisible(
        find.text('Commit 164').hitTestable(),
        500,
        scrollable: find.byType(Scrollable).first,
        maxScrolls: 100,
      );
      expect(find.text('Commit 164'), findsOneWidget);
      expect(find.text('Load next 100 commits'), findsNothing);
      final afterPaging = client.pageRequests.length;
      await tester.tap(find.byTooltip('Refresh Git History'));
      await tester.pumpAndSettle();
      expect(client.snapshotRequests, [160, 165]);
      expect(client.pageRequests.length, afterPaging);
      expect(find.text('Commit 164'), findsOneWidget);
      expect(find.text('Load next 100 commits'), findsNothing);
      client.historyChanged = true;
      await tester.tap(find.byTooltip('Refresh Git History'));
      await tester.pumpAndSettle();
      expect(client.snapshotRequests, [160, 165, 165]);
      expect(find.text('Commit 164'), findsNothing);
    },
  );

  testWidgets(
    'two history views share one in-flight Host page and both render it',
    (tester) async {
      final client = _GitClient()
        ..branchHistorySupported = true
        ..pagingSupported = true
        ..deferNextPage = true;
      tester.view.physicalSize = const Size(840, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            hostConnectionControllerProvider.overrideWith2(
              (_) => _Connection(client),
            ),
          ],
          child: const MaterialApp(
            home: Scaffold(
              body: Row(
                children: [
                  Expanded(
                    child: WorkspaceGitHistoryScreen(
                      key: ValueKey('history-left'),
                      hostId: 'host',
                      workspaceId: 'ws',
                      workspaceName: 'Main',
                      embedded: true,
                      visitScope: 'left',
                    ),
                  ),
                  Expanded(
                    child: WorkspaceGitHistoryScreen(
                      key: ValueKey('history-right'),
                      hostId: 'host',
                      workspaceId: 'ws',
                      workspaceName: 'Main',
                      embedded: true,
                      visitScope: 'right',
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(
        client.pageRequests.where((request) => request.$4 == null).length,
        1,
      );
      Finder inView(String name, Finder matching) =>
          find.descendant(of: find.byKey(ValueKey(name)), matching: matching);
      for (final name in ['history-left', 'history-right']) {
        final view = inView(name, find.byType(CustomScrollView));
        final loading = inView(name, find.text('Loading more commits…'));
        for (var i = 0; i < 100 && loading.evaluate().isEmpty; i++) {
          await tester.drag(view, const Offset(0, -500));
          await tester.pump(const Duration(milliseconds: 50));
        }
        expect(loading, findsOneWidget);
      }
      expect(
        client.pageRequests.where((request) => request.$4 == 60).length,
        1,
      );
      client.deferNextPage = false;
      client.pendingPage!.complete(
        client.pagedHistory(MobileGitBranchScope.head, null, 60, 100),
      );
      await tester.pumpAndSettle();
      for (final name in ['history-left', 'history-right']) {
        await tester.scrollUntilVisible(
          inView(name, find.text('Commit 60')).hitTestable(),
          500,
          scrollable: inView(name, find.byType(Scrollable)).first,
          maxScrolls: 100,
        );
        expect(inView(name, find.text('Commit 60')), findsOneWidget);
      }
      expect(
        client.pageRequests.where((request) => request.$4 == 60).length,
        1,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'branch picker searches exact remote identity and late page cannot replace it',
    (tester) async {
      final client = _GitClient()
        ..branchHistorySupported = true
        ..pagingSupported = true
        ..deferNextPage = true;
      await _mount(
        tester,
        client,
        const WorkspaceGitHistoryScreen(
          hostId: 'host',
          workspaceId: 'ws',
          workspaceName: 'Main',
        ),
      );
      await tester.pumpAndSettle();
      // Stop once automatic loading starts, before completing the deferred page.
      for (var i = 0; i < 100 && client.pendingPage == null; i++) {
        await tester.drag(
          find.byType(CustomScrollView).first,
          const Offset(0, -500),
        );
        await tester.pump(const Duration(milliseconds: 50));
      }
      expect(client.pendingPage, isNotNull);
      await tester.tap(find.byTooltip('Browse a branch'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      await tester.enterText(find.byType(TextField).last, 'origin/');
      await tester.pump();
      expect(find.text('origin/topic'), findsOneWidget);
      expect(find.text('feature/topic'), findsNothing);
      await tester.tap(find.text('origin/topic'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      await tester.pumpAndSettle();
      expect(client.pageRequests.last, (
        MobileGitBranchScope.all,
        'origin/topic',
        true,
        null,
        60,
      ));
      client.pendingPage!.complete(
        client.pagedHistory(MobileGitBranchScope.head, null, 60, 100),
      );
      await tester.pumpAndSettle();
      await tester.scrollUntilVisible(
        find.text('origin/topic · 1 refs · 60 commits').hitTestable(),
        -500,
        scrollable: find.byType(Scrollable).first,
        maxScrolls: 100,
      );
      expect(find.text('origin/topic · 1 refs · 60 commits'), findsOneWidget);
    },
  );

  testWidgets(
    'branch scopes and ref labels preserve comparison and full-file context',
    (tester) async {
      final client = _GitClient()
        ..branchHistorySupported = true
        ..fullContextSupported = true;
      await _mount(
        tester,
        client,
        const WorkspaceGitHistoryScreen(
          hostId: 'host',
          workspaceId: 'ws',
          workspaceName: 'Main',
        ),
      );
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.byTooltip('Remote branches'));
      await tester.tap(find.byTooltip('Remote branches'));
      await tester.pumpAndSettle();
      expect(find.text('origin/topic'), findsOneWidget);
      expect(find.text('Remote branches · 1 refs · 2 commits'), findsOneWidget);
      await tester.tap(find.text('Branch commit'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Changes'));
      await tester.pumpAndSettle();
      expect(client.branchComparisons, [(_base, _target)]);
      await tester.tap(find.text('src/a.dart'));
      await tester.pumpAndSettle();
      expect(client.branchPatches, [('src/a.dart', false)]);
      await tester.tap(find.byTooltip('Show full file'));
      await tester.pumpAndSettle();
      expect(client.branchPatches, [
        ('src/a.dart', false),
        ('src/a.dart', true),
      ]);
      expect(find.text('Full-file context'), findsOneWidget);
      await tester.pageBack();
      await tester.pumpAndSettle();
      await tester.pageBack();
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.byTooltip('Favorite branches'));
      await tester.tap(find.byTooltip('Favorite branches'));
      await tester.pumpAndSettle();
      expect(find.text('★ feature/topic'), findsOneWidget);
      expect(client.branchScopes, [
        MobileGitBranchScope.remote,
        MobileGitBranchScope.favorites,
      ]);
    },
  );

  testWidgets('switching scope hides stale rows and ignores a late response', (
    tester,
  ) async {
    final client = _GitClient()
      ..branchHistorySupported = true
      ..deferBranchHistory = true;
    await _mount(
      tester,
      client,
      const WorkspaceGitHistoryScreen(
        hostId: 'host',
        workspaceId: 'ws',
        workspaceName: 'Main',
      ),
    );
    await tester.pumpAndSettle();
    Future<void> select(String scope) async {
      await tester.ensureVisible(find.byTooltip(scope));
      await tester.tap(find.byTooltip(scope));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
    }

    await select('Remote branches');
    expect(find.text('Improve runtime'), findsNothing);
    await select('Favorite branches');
    client.pendingHistories[MobileGitBranchScope.favorites]!.complete(
      client.scopedHistory(MobileGitBranchScope.favorites),
    );
    await tester.pumpAndSettle();
    expect(find.text('★ feature/topic'), findsOneWidget);
    client.pendingHistories[MobileGitBranchScope.remote]!.complete(
      client.scopedHistory(MobileGitBranchScope.remote),
    );
    await tester.pumpAndSettle();
    expect(find.text('origin/topic'), findsNothing);
    expect(find.text('★ feature/topic'), findsOneWidget);
  });

  testWidgets(
    'history search is local and keeps loaded commit scope explicit',
    (tester) async {
      final client = _GitClient();
      await _mount(
        tester,
        client,
        const WorkspaceGitHistoryScreen(
          hostId: 'host',
          workspaceId: 'ws',
          workspaceName: 'Main',
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('Improve runtime'), findsOneWidget);
      expect(find.text('Update graph'), findsOneWidget);
      expect(find.byKey(const ValueKey('git-scope-toolbar')), findsNothing);
      await tester.enterText(find.byType(TextField), 'alice 修復');
      await tester.pumpAndSettle();
      expect(find.text('Improve runtime'), findsOneWidget);
      expect(find.text('Update graph'), findsNothing);
      expect(find.text('1 / 2 loaded commits'), findsOneWidget);
      expect(client.historyLimits, [60]);
    },
  );

  testWidgets(
    'large changed-file list builds only viewport rows and reaches tail',
    (tester) async {
      tester.view.physicalSize = const Size(320, 740);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final rows = _CountedChangedFiles(
        List.generate(
          200,
          (i) => MobileWorkspaceGitChangedFile(
            relativePath: 'src/file-$i.dart',
            status: 'modified',
          ),
        ),
      );
      final client = _GitClient()..comparisonFiles = rows;
      await _mount(
        tester,
        client,
        const WorkspaceGitCompareScreen(
          hostId: 'host',
          workspaceId: 'ws',
          baseCommit: _base,
          targetCommit: _target,
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('200 / 200 loaded files'), findsOneWidget);
      expect(rows.reads, lessThan(40));
      debugPrint(
        'Changed files: 200 logical rows, ${rows.reads} initial row reads',
      );
      expect(find.text('src/file-199.dart'), findsNothing);
      await tester.scrollUntilVisible(
        find.text('src/file-199.dart'),
        500,
        scrollable: find.byType(Scrollable).first,
        maxScrolls: 50,
      );
      expect(find.text('src/file-199.dart'), findsOneWidget);
      await tester.tap(find.text('src/file-199.dart'));
      await tester.pumpAndSettle();
      expect(client.patchRequests.last, (
        'ws',
        _base,
        _target,
        'src/file-199.dart',
      ));
      expect(client.compareCalls, 1);
    },
  );

  testWidgets(
    'AI menus capture the whole comparison or currently selected file',
    (tester) async {
      final client = _GitClient()..aiReviewSupported = true;
      await _mount(
        tester,
        client,
        const WorkspaceGitCompareScreen(
          hostId: 'host',
          workspaceId: 'ws',
          baseCommit: _base,
          targetCommit: _target,
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('AI diff review'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('AI Code Review'));
      await tester.pumpAndSettle();
      expect(find.text('Run review'), findsOneWidget);
      expect(client.aiSelections.single.relativePath, isNull);
      expect(client.aiSelections.single.baseCommit, _base);
      expect(client.aiSelections.single.targetCommit, _target);
      await tester.pageBack();
      await tester.pumpAndSettle();
      await tester.tap(find.text('src/a.dart'));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Next changed file'));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('AI diff review'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('AI Reading Diff'));
      await tester.pumpAndSettle();
      expect(client.aiSelections.last.relativePath, 'src/b.dart');
      expect(
        client.aiSelections.last.kind,
        MobileCommittedAiReviewKind.readingDiff,
      );
      expect(find.text('Run review'), findsOneWidget);
    },
  );

  testWidgets('changed files filter and switch within one exact comparison', (
    tester,
  ) async {
    final client = _GitClient();
    await _mount(
      tester,
      client,
      const WorkspaceGitCompareScreen(
        hostId: 'host',
        workspaceId: 'ws',
        baseCommit: _base,
        targetCommit: _target,
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byTooltip('AI diff review'), findsNothing);
    await tester.enterText(find.byType(TextField), 'a.dart');
    await tester.pumpAndSettle();
    expect(find.text('1 / 3 loaded files'), findsOneWidget);
    expect(find.text('src/b.dart'), findsNothing);
    await tester.tap(find.text('src/a.dart'));
    await tester.pumpAndSettle();
    expect(find.text('Diff: a.dart'), findsOneWidget);
    await tester.tap(find.byTooltip('Next changed file'));
    await tester.pumpAndSettle();
    expect(find.text('Diff: b.dart'), findsOneWidget);
    await tester.tap(find.text('src/b.dart'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).last, 'old.dart');
    await tester.pumpAndSettle();
    await tester.tap(find.text('src/c.dart'));
    await tester.pumpAndSettle();
    expect(find.text('Diff: c.dart'), findsOneWidget);
    expect(find.text('From src/old.dart'), findsOneWidget);
    expect(find.text('3/3+ files'), findsOneWidget);
    expect(client.compareCalls, 1);
    expect(client.patchRequests, [
      ('ws', _base, _target, 'src/a.dart'),
      ('ws', _base, _target, 'src/b.dart'),
      ('ws', _base, _target, 'src/c.dart'),
    ]);
    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(find.text('Changed files'), findsOneWidget);
  });

  testWidgets(
    'changed file status carries into diff navigation and can be changed in the picker',
    (tester) async {
      final client = _GitClient();
      await _mount(
        tester,
        client,
        const WorkspaceGitCompareScreen(
          hostId: 'host',
          workspaceId: 'ws',
          baseCommit: _base,
          targetCommit: _target,
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('All Statuses'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Modified (M)'));
      await tester.pumpAndSettle();
      expect(find.text('2 / 3 loaded files'), findsOneWidget);
      expect(find.text('src/c.dart'), findsNothing);
      expect(client.compareCalls, 1);
      await tester.tap(find.text('src/a.dart'));
      await tester.pumpAndSettle();
      expect(find.text('1/2+ files'), findsOneWidget);
      await tester.tap(find.byTooltip('Next changed file'));
      await tester.pumpAndSettle();
      expect(find.text('Diff: b.dart'), findsOneWidget);
      expect(find.text('2/2+ files'), findsOneWidget);
      await tester.tap(find.text('src/b.dart'));
      await tester.pumpAndSettle();
      await tester.tap(find.byType(MobileGitChangedFileStatusFilter).last);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Renamed (R)'));
      await tester.pumpAndSettle();
      expect(find.text('src/a.dart'), findsNothing);
      await tester.tap(find.text('src/c.dart'));
      await tester.pumpAndSettle();
      expect(find.text('Diff: c.dart'), findsOneWidget);
      expect(find.text('1/1+ files'), findsOneWidget);
      expect(client.compareCalls, 1);
      expect(client.patchRequests, [
        ('ws', _base, _target, 'src/a.dart'),
        ('ws', _base, _target, 'src/b.dart'),
        ('ws', _base, _target, 'src/c.dart'),
      ]);
      await tester.pageBack();
      await tester.pumpAndSettle();
      expect(find.text('Modified (M)'), findsOneWidget);
      expect(find.text('2 / 3 loaded files'), findsOneWidget);
    },
  );

  testWidgets(
    'historical diff revisit paints only exact cached file and preserves viewer on refresh',
    (tester) async {
      final client = _GitClient();
      await _mount(
        tester,
        client,
        const WorkspaceGitRevisionPatchScreen(
          hostId: 'host',
          workspaceId: 'ws',
          baseCommit: _base,
          targetCommit: _target,
          relativePath: 'src/a.dart',
          changedFiles: _files,
        ),
      );
      await tester.pumpAndSettle();
      final original = tester.state(find.byType(MobileGitPatchView));
      client.deferPatches = true;
      await tester.tap(find.byTooltip('Refresh historical diff'));
      await tester.pump();
      expect(find.textContaining('Showing cached diff'), findsOneWidget);
      expect(tester.state(find.byType(MobileGitPatchView)), same(original));
      client.pending['src/a.dart']!.complete(client.patch('src/a.dart'));
      await tester.pumpAndSettle();
      expect(tester.state(find.byType(MobileGitPatchView)), same(original));
      expect(find.textContaining('Showing cached diff'), findsNothing);
      await tester.tap(find.byTooltip('Next changed file'));
      await tester.pump();
      expect(find.byType(MobileGitPatchView), findsNothing);
      client.pending['src/b.dart']!.complete(client.patch('src/b.dart'));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Previous changed file'));
      await tester.pump();
      expect(find.textContaining('Showing cached diff'), findsOneWidget);
      expect(
        find.textContaining('patch for src/a.dart', findRichText: true),
        findsOneWidget,
      );
      expect(
        find.textContaining('patch for src/b.dart', findRichText: true),
        findsNothing,
      );
      client.pending['src/a.dart']!.completeError(
        StateError('Ref no longer reachable'),
      );
      await tester.pumpAndSettle();
      expect(find.byType(MobileGitPatchView), findsNothing);
      expect(find.textContaining('Cannot read Git patch'), findsOneWidget);
    },
  );

  testWidgets(
    'late and mismatched responses never appear under another file title',
    (tester) async {
      final client = _GitClient()..deferPatches = true;
      await _mount(
        tester,
        client,
        const WorkspaceGitRevisionPatchScreen(
          hostId: 'host',
          workspaceId: 'ws',
          baseCommit: _base,
          targetCommit: _target,
          relativePath: 'src/a.dart',
          changedFiles: _files,
        ),
      );
      client.pending['src/a.dart']!.complete(client.patch('src/a.dart'));
      await tester.pumpAndSettle();
      expect(
        find.textContaining('patch for src/a.dart', findRichText: true),
        findsOneWidget,
      );
      await tester.tap(find.byTooltip('Next changed file'));
      await tester.pump();
      expect(
        find.textContaining('patch for src/a.dart', findRichText: true),
        findsNothing,
      );
      await tester.tap(find.byTooltip('Next changed file'));
      await tester.pump();
      client.pending['src/c.dart']!.complete(client.patch('src/c.dart'));
      await tester.pumpAndSettle();
      client.pending['src/b.dart']!.complete(client.patch('src/b.dart'));
      await tester.pumpAndSettle();
      expect(
        find.textContaining('patch for src/c.dart', findRichText: true),
        findsOneWidget,
      );
      expect(
        find.textContaining('patch for src/b.dart', findRichText: true),
        findsNothing,
      );
      await tester.tap(find.byTooltip('Previous changed file'));
      await tester.pump();
      client.pending['src/b.dart']!.complete(client.patch('src/a.dart'));
      await tester.pumpAndSettle();
      expect(find.textContaining('Git patch does not match'), findsOneWidget);
      expect(
        find.textContaining('patch for src/a.dart', findRichText: true),
        findsNothing,
      );
    },
  );
  testWidgets('old Host keeps normal diff and no full-context control', (
    tester,
  ) async {
    final client = _GitClient();
    await _mount(
      tester,
      client,
      const WorkspaceFileDiffScreen(
        hostId: 'host',
        workspaceId: 'ws',
        relativePath: 'src/a.dart',
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byTooltip('Show full file'), findsNothing);
    expect(client.fullRequests, isEmpty);
    expect(find.textContaining('+new', findRichText: true), findsOneWidget);
  });

  testWidgets(
    'working file full context is explicit, searchable and reversible',
    (tester) async {
      final client = _GitClient()..fullContextSupported = true;
      await _mount(
        tester,
        client,
        const WorkspaceFileDiffScreen(
          hostId: 'host',
          workspaceId: 'ws',
          relativePath: 'src/a.dart',
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Show full file'));
      await tester.pumpAndSettle();
      expect(find.text('Full-file context'), findsOneWidget);
      await tester.enterText(find.byType(TextField), 'first');
      await tester.pumpAndSettle();
      expect(find.text('1/1'), findsOneWidget);
      expect(client.fullRequests, [('ws', null, null, 'src/a.dart')]);
      await tester.tap(find.byTooltip('Show patch context'));
      await tester.pumpAndSettle();
      expect(find.text('Full-file context'), findsNothing);
    },
  );

  testWidgets(
    'revision navigation keeps full mode and warns of truncated context',
    (tester) async {
      final client = _GitClient()
        ..fullContextSupported = true
        ..truncateFullContext = true;
      await _mount(
        tester,
        client,
        const WorkspaceGitRevisionPatchScreen(
          hostId: 'host',
          workspaceId: 'ws',
          baseCommit: _base,
          targetCommit: _target,
          relativePath: 'src/a.dart',
          changedFiles: _files,
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Show full file'));
      await tester.pumpAndSettle();
      expect(
        find.text('Full-file context requested · incomplete patch'),
        findsOneWidget,
      );
      expect(find.text('Patch truncated at 512 KiB.'), findsOneWidget);
      await tester.tap(find.byTooltip('Next changed file'));
      await tester.pumpAndSettle();
      expect(find.text('Diff: b.dart'), findsOneWidget);
      expect(client.fullRequests, [
        ('ws', _base, _target, 'src/a.dart'),
        ('ws', _base, _target, 'src/b.dart'),
      ]);
      expect(
        find.text('Full-file context requested · incomplete patch'),
        findsOneWidget,
      );
    },
  );
  testWidgets(
    'wide topology stays navigable on a narrow screen and search uses list view',
    (tester) async {
      MobileWorkspaceGitCommit commit(String id, List<String> parents) =>
          MobileWorkspaceGitCommit(
            id: id,
            summary: id,
            message: id,
            author: 'Test',
            timestamp: 0,
            parents: parents,
          );
      final client = _GitClient()
        ..customHistory = MobileWorkspaceGitHistory(
          branch: 'main',
          commits: [
            commit('merge-1', ['merge-2', ...List.generate(7, (i) => 'a$i')]),
            commit('merge-2', List.generate(8, (i) => 'b$i')),
            for (var i = 0; i < 7; i++) commit('a$i', []),
            for (var i = 0; i < 8; i++) commit('b$i', []),
          ],
        );
      await _mount(
        tester,
        client,
        const WorkspaceGitHistoryScreen(
          hostId: 'host',
          workspaceId: 'ws',
          workspaceName: 'Main',
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('HEAD graph · 15 lanes'), findsOneWidget);
      expect(find.byType(MobileGitGraphGutter), findsWidgets);
      expect(
        tester
            .widget<MobileGitGraphGutter>(
              find.byType(MobileGitGraphGutter).first,
            )
            .firstLane,
        0,
      );
      await tester.tap(find.byTooltip('Next graph lanes'));
      await tester.pumpAndSettle();
      expect(
        tester
            .widget<MobileGitGraphGutter>(
              find.byType(MobileGitGraphGutter).first,
            )
            .firstLane,
        greaterThan(0),
      );
      await tester.enterText(find.byType(TextField), 'merge-2');
      await tester.pumpAndSettle();
      expect(
        find.text('Search results use list view to preserve graph topology.'),
        findsOneWidget,
      );
      expect(find.byType(MobileGitGraphGutter), findsNothing);
      await tester.enterText(find.byType(TextField), '');
      await tester.pumpAndSettle();
      expect(find.byType(MobileGitGraphGutter), findsWidgets);
      await tester.tap(find.byTooltip('Show commit list'));
      await tester.pumpAndSettle();
      expect(find.byType(MobileGitGraphGutter), findsNothing);
      await tester.tap(find.byTooltip('Show Git Graph'));
      await tester.pumpAndSettle();
      expect(find.byType(MobileGitGraphGutter), findsWidgets);
      await tester.tap(find.text('Fit'));
      await tester.pumpAndSettle();
      final fitted = tester.widget<MobileGitGraphGutter>(
        find.byType(MobileGitGraphGutter).first,
      );
      expect(fitted.visibleLanes, 15);
      expect(fitted.firstLane, 0);
      expect(fitted.spacing, lessThan(MobileGitGraphGutter.laneWidth));
      expect(client.historyLimits, [60]);
      expect(tester.takeException(), isNull);
    },
  );
}
