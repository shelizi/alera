import 'dart:async';

import 'package:alera_mobile/src/app/localization/mobile_locale.dart';

import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/terminal/application/tabs_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_tab_view.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_working_tree_patch_pane.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_revision_patch_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

const _base = '1111111111111111111111111111111111111111';
const _head = '2222222222222222222222222222222222222222';
const _newHead = '3333333333333333333333333333333333333333';

class _GitTabs extends FakeTerminalClient {
  @override
  bool get supportsWorkspaceGitStatus => true;
  @override
  bool get supportsWorkspaceGitCompare => true;
}

typedef _AreaRequest = (String, String, MobileGitDiffArea, bool);
typedef _RevisionRequest = (String, String?, String, String, bool);

class _GitRuntime implements MobileRuntimeClient {
  bool retainedSupported = true;
  bool retainedReleased = false;
  final retainedComparisons = <Object>[];
  final retainedPatches = <(Object, String, bool)>[];

  @override
  bool get supportsWorkspaceGitRetainedReviewDiff => retainedSupported;

  @override
  Future<MobileWorkspaceGitComparison> compareRetainedReviewDiff(
    MobileRetainedReviewDiffSelection selection,
  ) async {
    retainedComparisons.add(selection.identity);
    if (retainedReleased) throw StateError('Retained range released');
    return MobileWorkspaceGitComparison(
      baseCommit: selection.baseCommit,
      targetCommit: selection.targetCommit,
      items: const [
        MobileWorkspaceGitChangedFile(
          relativePath: 'src/a.dart',
          status: 'modified',
        ),
        MobileWorkspaceGitChangedFile(
          relativePath: 'src/b.dart',
          status: 'added',
        ),
      ],
      truncated: false,
    );
  }

  @override
  Future<MobileWorkspaceGitRevisionPatch> loadRetainedReviewPatch(
    MobileRetainedReviewDiffSelection selection, {
    required String relativePath,
    bool fullContext = false,
  }) async {
    retainedPatches.add((selection.identity, relativePath, fullContext));
    if (retainedReleased) throw StateError('Retained range released');
    return MobileWorkspaceGitRevisionPatch(
      baseCommit: selection.baseCommit,
      targetCommit: selection.targetCommit,
      relativePath: relativePath,
      patch: '@@ -1 +1 @@\n-before\n+retained $relativePath',
      truncated: false,
      fullContext: fullContext,
    );
  }

  bool scoped = true;
  bool wrongArea = false;
  int statuses = 0;
  bool deferFirst = false;
  Completer<MobileWorkspaceFileDiff>? pending;
  Completer<MobileWorkspaceFileDiff>? nextPatch;
  Completer<MobileWorkspaceGitStatus>? nextStatus;
  final areas = <_AreaRequest>[];
  final comparisons = <(String, String?, String)>[];
  final revisions = <_RevisionRequest>[];

  @override
  bool get supportsWorkspaceGitStatus => true;
  @override
  bool get supportsWorkspaceGitDiffArea => scoped;
  @override
  bool get supportsWorkspaceGitCompare => true;
  @override
  bool get supportsWorkspaceGitBranchHistory => true;
  @override
  bool get supportsWorkspaceGitFullContext => true;
  @override
  bool get supportsCommittedAiReview => false;
  @override
  bool get supportsWorkingTreeReadingDiff => false;
  @override
  bool get supportsWorkspaceGitPartialStage => false;
  @override
  bool get supportsWorkspaceTextEdit => false;

  @override
  Future<MobileWorkspaceGitStatus> loadWorkspaceGitStatus(
    String workspaceId, {
    bool initial = false,
  }) async {
    expect(workspaceId, 'workspace-1');
    statuses++;
    final deferred = nextStatus;
    nextStatus = null;
    if (deferred != null) return deferred.future;
    return const MobileWorkspaceGitStatus(
      items: [
        MobileWorkspaceGitStatusEntry(
          relativePath: 'src/a.dart',
          status: 'modified',
          staged: true,
          unstaged: true,
        ),
        MobileWorkspaceGitStatusEntry(
          relativePath: 'src/new.dart',
          status: 'added',
          unstaged: true,
          untracked: true,
        ),
      ],
      truncated: false,
    );
  }

  @override
  Future<MobileWorkspaceFileDiff> diffWorkspaceFileArea({
    required String workspaceId,
    required String relativePath,
    required MobileGitDiffArea area,
    bool fullContext = false,
  }) async {
    areas.add((workspaceId, relativePath, area, fullContext));
    final deferred = nextPatch;
    nextPatch = null;
    if (deferred != null) return deferred.future;
    if (deferFirst && areas.length == 1) {
      return (pending = Completer<MobileWorkspaceFileDiff>()).future;
    }
    return MobileWorkspaceFileDiff(
      relativePath: relativePath,
      patch: '@@ -1 +1 @@\n-before\n+${area.name} $relativePath',
      truncated: false,
      fullContext: fullContext,
      area: wrongArea ? 'staged' : area.name,
    );
  }

  @override
  Future<MobileWorkspaceGitComparison> compareWorkspaceGitBranchCommits({
    required String workspaceId,
    String? baseCommit,
    required String targetCommit,
  }) async {
    comparisons.add((workspaceId, baseCommit, targetCommit));
    return MobileWorkspaceGitComparison(
      baseCommit: baseCommit,
      targetCommit: targetCommit,
      includeBranches: true,
      items: const [
        MobileWorkspaceGitChangedFile(
          relativePath: 'src/a.dart',
          status: 'modified',
        ),
        MobileWorkspaceGitChangedFile(
          relativePath: 'src/b.dart',
          status: 'modified',
        ),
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
  }) async {
    revisions.add((
      workspaceId,
      baseCommit,
      targetCommit,
      relativePath,
      fullContext,
    ));
    return MobileWorkspaceGitRevisionPatch(
      baseCommit: baseCommit,
      targetCommit: targetCommit,
      relativePath: relativePath,
      includeBranches: true,
      fullContext: fullContext,
      truncated: false,
      patch: '@@ -1 +1 @@\n-before\n+$relativePath $targetCommit',
    );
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

WorkspaceTabSummary _tab(
  String id,
  String title,
  Map<String, Object?> payload,
) => WorkspaceTabSummary(
  id: id,
  workspaceId: 'workspace-1',
  kind: 'gitDiff',
  title: title,
  payload: payload,
);

Future<_GitTabs> _mount(
  WidgetTester tester,
  _GitRuntime runtime,
  List<WorkspaceTabSummary> tabs, {
  Size size = const Size(390, 844),
  double textScale = 1,
  ValueNotifier<Locale>? locale,
}) async {
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  final client = _GitTabs()..tabs = tabs;
  addTearDown(client.dispose);
  Widget app(Locale? language) => MaterialApp(
    locale: language,
    supportedLocales: mobileSupportedLocales,
    localizationsDelegates: GlobalMaterialLocalizations.delegates,
    builder: (context, child) => MediaQuery(
      data: MediaQuery.of(context)
          .copyWith(textScaler: TextScaler.linear(textScale)),
      child: child!,
    ),
    home: WorkspaceTabsScreen(
      hostId: 'host-1',
      initialTabId: tabs.first.id,
      selectFallbackTab: false,
      workspace: const WorkspaceSummary(
        id: 'workspace-1',
        projectId: 'project-1',
        name: 'Workspace',
        path: '/repo',
      ),
    ),
  );
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        terminalClientProvider('host-1').overrideWith((ref) async => client),
        workspaceClientProvider('host-1').overrideWith((ref) async => client),
        hostConnectionControllerProvider.overrideWith2(
          (_) => _Connection(runtime),
        ),
      ],
      child: locale == null
          ? app(null)
          : ValueListenableBuilder<Locale>(
              valueListenable: locale,
              builder: (_, language, _) => app(language),
            ),
    ),
  );
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 300));
  return client;
}

String _patch(WidgetTester tester) =>
    tester.widget<MobileGitPatchView>(find.byType(MobileGitPatchView)).patch;

Future<void> _tap(WidgetTester tester, Finder finder) async {
  await tester.ensureVisible(finder);
  await tester.tap(finder);
  await tester.pumpAndSettle();
}

void main() {
  testWidgets(
    'Classic PR diff opens retained snapshot and navigates exact file patches',
    (tester) async {
      final runtime = _GitRuntime();
      final payload = <String, Object?>{
        'gitDiffSource': 'pullRequest',
        'gitDiffScope': 'all',
        'gitDiffCommitOid': _head,
        'gitDiffParentOid': _base,
        'gitDiffPullRequestNumber': 7,
        'gitDiffHostedReviewRetentionId': 'a' * 32,
      };
      final selection = MobileRetainedReviewDiffSelection.fromTab(
        workspaceId: 'workspace-1',
        tabId: 'pr',
        payload: payload,
      )!;
      final client = await _mount(tester, runtime, [
        _tab('pr', 'Pull request #7', payload),
      ]);
      await tester.pumpAndSettle();
      expect(runtime.retainedComparisons, [selection.identity]);
      expect(runtime.retainedPatches, [
        (selection.identity, 'src/a.dart', false),
      ]);
      expect(runtime.comparisons, isEmpty);
      expect(runtime.revisions, isEmpty);
      expect(_patch(tester), contains('retained src/a.dart'));
      await _tap(tester, find.byTooltip('Next changed file'));
      expect(runtime.retainedPatches.last, (
        selection.identity,
        'src/b.dart',
        false,
      ));
      await _tap(tester, find.byTooltip('Show full file'));
      expect(runtime.retainedPatches.last, (
        selection.identity,
        'src/b.dart',
        true,
      ));
      runtime.retainedReleased = true;
      await _tap(tester, find.byTooltip('Refresh historical diff'));
      expect(find.textContaining('Retained range released'), findsOneWidget);
      expect(find.byType(MobileGitPatchView), findsNothing);
      expect(client.attachments, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'saved PR diff refuses legacy Host without falling back to generic comparisons',
    (tester) async {
      final runtime = _GitRuntime()..retainedSupported = false;
      await _mount(tester, runtime, [
        _tab('pr', 'Pull request #7', {
          'gitDiffSource': 'pullRequest',
          'gitDiffScope': 'all',
          'gitDiffCommitOid': _head,
          'gitDiffParentOid': _base,
          'gitDiffPullRequestNumber': 7,
          'gitDiffHostedReviewRetentionId': 'a' * 32,
        }),
      ]);
      await tester.pumpAndSettle();
      expect(
        find.textContaining(
          'Update the paired Host to view saved pull request diffs',
        ),
        findsOneWidget,
      );
      expect(runtime.retainedComparisons, isEmpty);
      expect(runtime.comparisons, isEmpty);
      expect(runtime.revisions, isEmpty);
    },
  );

  test(
    'saved PR selection validates identity and rejects mismatched receipts',
    () {
      final payload = <String, Object?>{
        'gitDiffSource': 'pullRequest',
        'gitDiffScope': 'all',
        'gitDiffCommitOid': _head,
        'gitDiffParentOid': _base,
        'gitDiffPullRequestNumber': 7,
        'gitDiffHostedReviewRetentionId': 'a' * 32,
      };
      MobileRetainedReviewDiffSelection? selection(
        Map<String, Object?> value,
      ) => MobileRetainedReviewDiffSelection.fromTab(
        workspaceId: 'workspace-1',
        tabId: 'pr',
        payload: value,
      );
      expect(selection(payload), isNotNull);
      for (final altered in [
        {...payload, 'gitDiffSource': 'commit'},
        {...payload, 'gitDiffRoot': 'nested'},
        {...payload, 'gitDiffScope': 'file'},
        {...payload, 'gitDiffPullRequestNumber': 0},
        {...payload, 'gitDiffParentOid': 'main'},
        {...payload, 'gitDiffHostedReviewRetentionId': '../bad'},
      ]) {
        expect(selection(altered), isNull);
      }
      final saved = selection(payload)!;
      final receipt = {...saved.toJson(), 'includeBranches': false};
      expect(() => saved.checkReceipt(receipt), returnsNormally);
      for (final altered in [
        {...receipt, 'tabId': 'other'},
        {...receipt, 'workspaceId': 'other'},
        {...receipt, 'number': 8},
        {...receipt, 'retentionId': 'b' * 32},
        {...receipt, 'baseCommit': _newHead},
        {...receipt, 'includeBranches': true},
      ]) {
        expect(() => saved.checkReceipt(altered), throwsFormatException);
      }
    },
  );

  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  testWidgets(
    'same-scope patch refresh retains viewport and replacement client hides previous data',
    (tester) async {
      final host = _GitRuntime();
      final patch =
          '@@ -1,150 +1,150 @@\n${List.generate(150, (i) => ' context row $i').join('\n')}';
      MobileWorkspaceFileDiff diff(String text) => MobileWorkspaceFileDiff(
        relativePath: 'src/a.dart',
        patch: text,
        truncated: false,
        area: 'unstaged',
      );
      host.nextPatch = Completer<MobileWorkspaceFileDiff>()
        ..complete(diff(patch));
      Future<void> mount(_GitRuntime client, int epoch) => tester.pumpWidget(
        ProviderScope(
          child: MaterialApp(
            home: Scaffold(
              body: MobileWorkingTreePatchPane(
                client: client,
                hostId: 'host-1',
                workspaceId: 'workspace-1',
                relativePath: 'src/a.dart',
                area: MobileGitDiffArea.unstaged,
                fullContext: false,
                refreshEpoch: epoch,
                emptyMessage: 'Empty',
                errorPrefix: 'Failed',
              ),
            ),
          ),
        ),
      );
      await mount(host, 0);
      await tester.pumpAndSettle();
      final view = find.byType(MobileGitPatchView);
      final original = tester.state(view);
      ScrollController controller() => tester
          .widget<ListView>(
            find.descendant(of: view, matching: find.byType(ListView)),
          )
          .controller!;
      controller().jumpTo(650);
      await tester.pumpAndSettle();
      final before = controller().offset;
      final pending = Completer<MobileWorkspaceFileDiff>();
      host.nextPatch = pending;
      await mount(host, 1);
      await tester.pump();
      expect(tester.state(view), same(original));
      expect(controller().offset, before);
      pending.complete(
        diff(patch.replaceFirst('context row 149', 'context row changed')),
      );
      await tester.pumpAndSettle();
      expect(tester.state(view), same(original));
      expect(controller().offset, closeTo(before, 0.1));
      expect(_patch(tester), contains('context row changed'));
      final replacement = _GitRuntime();
      final next = Completer<MobileWorkspaceFileDiff>();
      replacement.nextPatch = next;
      await mount(replacement, 1);
      await tester.pump();
      expect(view, findsNothing);
      next.complete(diff('new Host patch'));
      await tester.pumpAndSettle();
      expect(_patch(tester), 'new Host patch');
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('locale changes preserve the open diff picker and exact area', (
    tester,
  ) async {
    final runtime = _GitRuntime();
    final locale = ValueNotifier(const Locale('en'));
    addTearDown(locale.dispose);
    await _mount(tester, runtime, [
      _tab('all', 'All Changes', {'gitDiffScope': 'all'}),
    ], locale: locale);
    await tester.pumpAndSettle();
    expect(find.byTooltip('Open workspace panel'), findsOneWidget);
    final baseline = List.of(runtime.areas);
    expect(baseline.single, (
      'workspace-1',
      'src/a.dart',
      MobileGitDiffArea.unstaged,
      false,
    ));
    await _tap(tester, find.widgetWithText(TextButton, 'src/a.dart'));
    Finder field(String hint) => find.widgetWithText(TextField, hint);
    await tester.enterText(field('Search changed files or areas'), 'src/a');
    await tester.pumpAndSettle();
    for (final (language, hint, staged) in const [
      (Locale('zh', 'TW'), '搜尋異動檔案或區段', '已暫存'),
      (Locale('zh', 'CN'), '搜索变更文件或区段', '已暂存'),
      (Locale('ja'), '変更ファイルまたは区分を検索', 'ステージ済み'),
    ]) {
      locale.value = language;
      await tester.pumpAndSettle();
      expect(tester.widget<TextField>(field(hint)).controller!.text, 'src/a');
      expect(runtime.areas, baseline);
      final chosen = find.widgetWithText(ListTile, staged);
      expect(chosen, findsOneWidget);
      expect(tester.widget<ListTile>(chosen).selected, isFalse);
    }
    await tester.enterText(field('変更ファイルまたは区分を検索'), 'ステージ済み');
    await tester.pumpAndSettle();
    expect(find.byType(ListTile), findsOneWidget);
    await _tap(tester, find.widgetWithText(ListTile, 'ステージ済み'));
    expect(runtime.areas, [
      ...baseline,
      ('workspace-1', 'src/a.dart', MobileGitDiffArea.staged, false),
    ]);
    expect(find.byTooltip('次の変更区分'), findsOneWidget);
    expect(find.byTooltip('ワークスペースパネルを開く'), findsOneWidget);
    expect(_patch(tester), contains('staged src/a.dart'));
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'refresh retains exact selected area and mounted patch until validated',
    (tester) async {
      final runtime = _GitRuntime();
      await _mount(tester, runtime, [
        _tab('all', 'All Changes', {'gitDiffScope': 'all'}),
      ]);
      await tester.pumpAndSettle();
      await _tap(tester, find.byTooltip('Next changed area'));
      await _tap(tester, find.widgetWithText(ChoiceChip, 'Side by side'));
      await tester.enterText(find.byType(TextField).last, 'staged');
      await tester.pumpAndSettle();
      final view = find.byType(MobileGitPatchView);
      final copy = find.byWidgetPredicate(
        (w) => w is IconButton && w.tooltip == 'Copy patch',
      );
      final state = tester.state(view);
      final initial = tester.widget<MobileGitPatchView>(view).snapshot!;
      final pendingCatalog = Completer<MobileWorkspaceGitStatus>();
      final pendingPatch = Completer<MobileWorkspaceFileDiff>();
      runtime.nextStatus = pendingCatalog;
      runtime.nextPatch = pendingPatch;
      await tester.tap(find.byTooltip('Refresh changed files'));
      await tester.pump();
      expect(
        find.text('Showing cached changed files · Updating…'),
        findsOneWidget,
      );
      expect(tester.widget<IconButton>(copy).onPressed, isNull);
      expect(tester.state(view), same(state));
      expect(_patch(tester), contains('staged src/a.dart'));
      pendingCatalog.complete(
        const MobileWorkspaceGitStatus(
          items: [
            MobileWorkspaceGitStatusEntry(
              relativePath: 'src/new.dart',
              status: 'added',
              untracked: true,
              unstaged: true,
            ),
            MobileWorkspaceGitStatusEntry(
              relativePath: 'src/a.dart',
              status: 'modified',
              staged: true,
            ),
          ],
          truncated: false,
        ),
      );
      for (var i = 0; i < 10 && runtime.areas.length < 3; i++) {
        await tester.pump(const Duration(milliseconds: 20));
      }
      expect(runtime.areas.last, (
        'workspace-1',
        'src/a.dart',
        MobileGitDiffArea.staged,
        false,
      ));
      expect(find.text('Showing cached diff · Updating…'), findsOneWidget);
      expect(tester.state(view), same(state));
      expect(tester.widget<IconButton>(copy).onPressed, isNull);
      pendingPatch.complete(initial);
      await tester.pumpAndSettle();
      expect(tester.state(view), same(state));
      expect(
        tester
            .widget<ChoiceChip>(find.widgetWithText(ChoiceChip, 'Side by side'))
            .selected,
        isTrue,
      );
      expect(
        tester.widget<TextField>(find.byType(TextField).last).controller!.text,
        'staged',
      );
      expect(tester.widget<IconButton>(copy).onPressed, isNotNull);
      expect(runtime.statuses, 2);
      expect(runtime.areas, hasLength(3));
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'return to Git tab shows cached exact patch before fresh Host receipt',
    (tester) async {
      final runtime = _GitRuntime();
      await _mount(tester, runtime, [
        _tab('all', 'All Changes', {'gitDiffScope': 'all'}),
        fakeTab(id: 'term', title: 'Terminal'),
      ]);
      await tester.pumpAndSettle();
      await _tap(tester, find.byTooltip('Next changed area'));
      await _tap(tester, find.byTooltip('Show full file'));
      await _tap(tester, find.widgetWithText(ChoiceChip, 'Side by side'));
      await _tap(tester, find.widgetWithText(FilterChip, 'Changes only'));
      await tester.enterText(find.byType(TextField).last, 'staged');
      await tester.pumpAndSettle();
      await _tap(tester, find.text('Terminal'));
      final pending = Completer<MobileWorkspaceFileDiff>();
      runtime.nextPatch = pending;
      await tester.tap(find.text('All Changes'));
      for (var i = 0; i < 20 && runtime.areas.length < 4; i++) {
        await tester.pump(const Duration(milliseconds: 30));
      }
      await tester.pump(const Duration(milliseconds: 250));
      expect(runtime.areas, hasLength(4));
      expect(runtime.areas.last, (
        'workspace-1',
        'src/a.dart',
        MobileGitDiffArea.staged,
        true,
      ));
      expect(find.text('Showing cached diff · Updating…'), findsOneWidget);
      expect(_patch(tester), contains('staged src/a.dart'));
      expect(
        tester
            .widget<ChoiceChip>(find.widgetWithText(ChoiceChip, 'Side by side'))
            .selected,
        isTrue,
      );
      expect(
        tester
            .widget<FilterChip>(find.widgetWithText(FilterChip, 'Changes only'))
            .selected,
        isTrue,
      );
      expect(
        tester.widget<TextField>(find.byType(TextField).last).controller!.text,
        'staged',
      );
      pending.complete(
        const MobileWorkspaceFileDiff(
          relativePath: 'src/a.dart',
          patch: 'wrong area',
          area: 'unstaged',
          fullContext: true,
          truncated: false,
        ),
      );
      await tester.pumpAndSettle();
      expect(find.byType(MobileGitPatchView), findsNothing);
      expect(find.text('Cannot load Git patch'), findsOneWidget);
      expect(find.widgetWithText(TextButton, 'Retry'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'remounted patch restores row and split offset without leaking to another tab',
    (tester) async {
      final runtime = _GitRuntime();
      final text =
          '@@ -1,180 +1,180 @@\n${List.generate(180, (i) => ' context row $i ${'wide text ' * 20}').join('\n')}';
      final diff = MobileWorkspaceFileDiff(
        relativePath: 'src/a.dart',
        patch: text,
        truncated: false,
        area: 'unstaged',
      );
      final scope = ProviderContainer();
      addTearDown(scope.dispose);
      Future<void> mount(String? tab) async {
        if (tab != null) {
          runtime.nextPatch = Completer<MobileWorkspaceFileDiff>()
            ..complete(diff);
        }
        await tester.pumpWidget(
          UncontrolledProviderScope(
            container: scope,
            child: MaterialApp(
              home: Scaffold(
                body: tab == null
                    ? const Text('Away')
                    : MobileWorkingTreePatchPane(
                        key: ValueKey(tab),
                        client: runtime,
                        hostId: 'host-1',
                        workspaceId: 'workspace-1',
                        relativePath: 'src/a.dart',
                        area: MobileGitDiffArea.unstaged,
                        fullContext: false,
                        refreshEpoch: 0,
                        visitScope: tab,
                        emptyMessage: 'Empty',
                        errorPrefix: 'Failed',
                      ),
              ),
            ),
          ),
        );
        await tester.pumpAndSettle();
      }

      ScrollController controller() => tester
          .widget<ListView>(
            find.descendant(
              of: find.byType(MobileGitPatchView),
              matching: find.byType(ListView),
            ),
          )
          .controller!;
      await mount('tab-a');
      await _tap(tester, find.widgetWithText(ChoiceChip, 'Side by side'));
      controller().jumpTo(780);
      final slider = find.descendant(
        of: find.byType(MobileGitPatchView),
        matching: find.byType(Slider),
      );
      tester.widget<Slider>(slider).onChanged!(120);
      await tester.pumpAndSettle();
      final original = controller().offset;
      await mount(null);
      await mount('tab-b');
      expect(
        tester
            .widget<ChoiceChip>(find.widgetWithText(ChoiceChip, 'Unified'))
            .selected,
        isTrue,
      );
      expect(controller().offset, 0);
      await mount(null);
      await mount('tab-a');
      expect(
        tester
            .widget<ChoiceChip>(find.widgetWithText(ChoiceChip, 'Side by side'))
            .selected,
        isTrue,
      );
      expect(controller().offset, closeTo(original, 0.1));
      expect(tester.widget<Slider>(slider).value, closeTo(120, 0.1));
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'narrow Git Diff keeps filename navigation and actions reachable',
    (tester) async {
      final runtime = _GitRuntime();
      await _mount(
        tester,
        runtime,
        [
          _tab('all', 'All Changes', {'gitDiffScope': 'all'}),
        ],
        size: const Size(320, 640),
        textScale: 1.25,
      );
      await tester.pumpAndSettle();
      expect(find.text('src/a.dart').hitTestable(), findsOneWidget);
      expect(
        tester.getCenter(find.byTooltip('Show full file')).dy,
        greaterThan(tester.getCenter(find.byTooltip('Next changed area')).dy),
      );
      await _tap(tester, find.byTooltip('Next changed area'));
      expect(_patch(tester), contains('staged src/a.dart'));
      await _tap(tester, find.byTooltip('Show full file'));
      expect(runtime.areas.last.$4, isTrue);
      await _tap(tester, find.text('src/a.dart'));
      expect(find.text('src/new.dart').hitTestable(), findsOneWidget);
      await _tap(tester, find.text('src/new.dart'));
      expect(_patch(tester), contains('untracked src/new.dart'));
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'desktop working-tree all-files diff preserves staged, unstaged and untracked identity',
    (tester) async {
      final runtime = _GitRuntime();
      final client = await _mount(tester, runtime, [
        _tab('all', 'All Changes', {'gitDiffScope': 'all'}),
        fakeTab(id: 'term', title: 'Terminal'),
      ]);
      await tester.pumpAndSettle();
      expect(runtime.statuses, 1);
      expect(runtime.areas, [
        ('workspace-1', 'src/a.dart', MobileGitDiffArea.unstaged, false),
      ]);
      expect(_patch(tester), contains('unstaged src/a.dart'));
      await _tap(tester, find.byTooltip('Next changed area'));
      expect(_patch(tester), contains('staged src/a.dart'));
      await _tap(tester, find.byTooltip('Show full file'));
      expect(runtime.areas.last, (
        'workspace-1',
        'src/a.dart',
        MobileGitDiffArea.staged,
        true,
      ));
      await _tap(tester, find.text('src/a.dart'));
      await tester.enterText(find.byType(TextField).last, 'untracked');
      await tester.pumpAndSettle();
      await _tap(tester, find.text('src/new.dart'));
      expect(runtime.areas.last, (
        'workspace-1',
        'src/new.dart',
        MobileGitDiffArea.untracked,
        true,
      ));
      expect(_patch(tester), contains('untracked src/new.dart'));
      expect(client.attachments, isEmpty);
      await _tap(tester, find.text('Terminal'));
      expect(find.byType(TerminalTabView), findsOneWidget);
      expect(client.attachments.single.tabId, 'term');
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'saved branch comparison uses pinned OIDs and retargeting replaces the comparison',
    (tester) async {
      final runtime = _GitRuntime();
      final initial = _tab('compare', 'Compare main...topic', {
        'gitDiffScope': 'all',
        'gitDiffSource': 'branchCompare',
        'gitBranchCompareMode': 'mergeBase',
        'gitDiffCommitOid': _head,
        'gitDiffParentOid': _base,
        'gitBranchCompareBaseRef': 'main',
        'gitBranchCompareHeadRef': 'topic',
      });
      final client = await _mount(tester, runtime, [initial]);
      await tester.pumpAndSettle();
      expect(runtime.comparisons, [('workspace-1', _base, _head)]);
      expect(runtime.revisions, [
        ('workspace-1', _base, _head, 'src/a.dart', false),
      ]);
      expect(find.byType(WorkspaceGitRevisionPatchScreen), findsOneWidget);
      await _tap(tester, find.byTooltip('Next changed file'));
      expect(runtime.revisions.last, (
        'workspace-1',
        _base,
        _head,
        'src/b.dart',
        false,
      ));
      final container = ProviderScope.containerOf(
        tester.element(find.byType(WorkspaceTabsScreen)),
      );
      client.tabs = [
        _tab(initial.id, initial.title, {
          ...initial.payload,
          'gitDiffCommitOid': _newHead,
        }),
      ];
      container.invalidate(tabsControllerProvider('host-1', 'workspace-1'));
      await tester.pumpAndSettle();
      expect(runtime.comparisons.last, ('workspace-1', _base, _newHead));
      expect(runtime.revisions.last, (
        'workspace-1',
        _base,
        _newHead,
        'src/a.dart',
        false,
      ));
      expect(_patch(tester), contains(_newHead));
      expect(client.attachments, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'single-area diff rejects a wrong area response and old Hosts never fall back to HEAD',
    (tester) async {
      final runtime = _GitRuntime()..wrongArea = true;
      final client = await _mount(tester, runtime, [
        _tab('single', 'Unstaged a.dart', {
          'gitDiffScope': 'file',
          'gitDiffArea': 'unstaged',
          'filePath': 'src/a.dart',
        }),
      ]);
      await tester.pumpAndSettle();
      expect(runtime.statuses, 0);
      expect(runtime.areas.single, (
        'workspace-1',
        'src/a.dart',
        MobileGitDiffArea.unstaged,
        false,
      ));
      expect(find.byType(MobileGitPatchView), findsNothing);
      expect(find.text('Cannot load Git patch'), findsOneWidget);
      expect(find.widgetWithText(TextButton, 'Retry'), findsOneWidget);
      runtime.scoped = false;
      final container = ProviderScope.containerOf(
        tester.element(find.byType(WorkspaceTabsScreen)),
      );
      container.invalidate(hostConnectionControllerProvider('host-1'));
      await tester.pumpAndSettle();
      expect(find.textContaining('Update the Host for staged'), findsOneWidget);
      expect(runtime.areas, hasLength(1));
      expect(client.attachments, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('late working-tree patch cannot replace a newly selected area', (
    tester,
  ) async {
    final runtime = _GitRuntime()..deferFirst = true;
    await _mount(tester, runtime, [
      _tab('fileAll', 'All a.dart', {
        'gitDiffScope': 'fileAll',
        'filePath': 'src/a.dart',
      }),
    ]);
    // Advance the provider/FutureBuilder chain without waiting for the
    // intentionally unresolved patch or its indeterminate progress spinner.
    for (var frame = 0; frame < 20 && runtime.areas.isEmpty; frame++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
    expect(runtime.areas.single, (
      'workspace-1',
      'src/a.dart',
      MobileGitDiffArea.untracked,
      false,
    ));
    await _tap(tester, find.byTooltip('Next changed area'));
    expect(_patch(tester), contains('unstaged src/a.dart'));
    runtime.pending!.complete(
      const MobileWorkspaceFileDiff(
        relativePath: 'src/a.dart',
        patch: 'stale patch',
        truncated: false,
        area: 'untracked',
      ),
    );
    await tester.pumpAndSettle();
    expect(_patch(tester), contains('unstaged src/a.dart'));
    expect(tester.takeException(), isNull);
  });
}
