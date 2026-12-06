import 'dart:async';

import 'package:alera_mobile/src/app/app_navigation.dart';
import 'package:alera_mobile/src/app/edge_back_navigation.dart';
import 'package:alera_mobile/src/app/theme/alera_theme.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_content_search_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_directory_browser_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_picker_sheet.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_status_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

class _Host implements MobileRuntimeClient {
  final directories = <(String, bool)>[];
  final areas = <(String, MobileGitDiffArea, bool)>[];
  final stages = <(String, bool)>[];
  bool scoped = true;
  bool wrongArea = false;
  int combinedReads = 0;
  @override
  bool get supportsWorkspaceContentSearch => true;
  @override
  bool get supportsWorkspaceTextCreate => true;
  @override
  bool get supportsWorkspaceTextTrash => true;
  @override
  bool get supportsWorkspaceGitDiffArea => scoped;
  @override
  bool get supportsWorkspaceGitFullContext => true;
  @override
  bool get supportsWorkspaceGitStage => true;
  @override
  bool get supportsWorkspaceGitBatch => true;
  @override
  bool get supportsWorkspaceGitStash => false;
  @override
  bool get supportsWorkspaceGitSync => false;
  @override
  bool get supportsWorkspaceGitDiscard => true;
  @override
  bool get supportsWorkspaceGitCommit => true;
  @override
  bool get supportsWorkspaceGitHistory => false;

  @override
  Future<MobileWorkspaceDirectoryPage> listWorkspaceDirectory({
    required String workspaceId,
    String relativePath = '',
    int offset = 0,
    int limit = 100,
    bool showHidden = false,
  }) async {
    expect(workspaceId, 'workspace');
    directories.add((relativePath, showHidden));
    final name = switch (relativePath) {
      '' => 'src',
      'src' => 'nested',
      _ => 'leaf.dart',
    };
    return MobileWorkspaceDirectoryPage(
      items: [
        MobileWorkspaceDirectoryEntry(
          name: name,
          relativePath: relativePath.isEmpty ? name : '$relativePath/$name',
          isDirectory: relativePath != 'src/nested',
          sizeBytes: 5,
        ),
      ],
      nextOffset: 1,
      hasMore: false,
    );
  }

  @override
  Future<MobileWorkspaceGitStatus> loadWorkspaceGitStatus(
    String workspaceId,
  ) async => const MobileWorkspaceGitStatus(
    items: [
      MobileWorkspaceGitStatusEntry(
        relativePath: 'src/main.dart',
        status: 'modified',
        staged: true,
        unstaged: true,
      ),
      MobileWorkspaceGitStatusEntry(
        relativePath: 'new.txt',
        status: 'added',
        untracked: true,
        unstaged: true,
      ),
    ],
    truncated: false,
  );

  @override
  Future<MobileWorkspaceFileDiff> diffWorkspaceFileArea({
    required String workspaceId,
    required String relativePath,
    required MobileGitDiffArea area,
    bool fullContext = false,
  }) async {
    areas.add((relativePath, area, fullContext));
    return MobileWorkspaceFileDiff(
      relativePath: relativePath,
      patch: '@@ -1 +1 @@\n-old\n+${area.name}',
      truncated: false,
      fullContext: fullContext,
      area: wrongArea ? 'incorrect' : area.name,
    );
  }

  @override
  Future<MobileWorkspaceFileDiff> diffWorkspaceFile({
    required String workspaceId,
    required String relativePath,
  }) async {
    combinedReads++;
    return MobileWorkspaceFileDiff(
      relativePath: relativePath,
      patch: '@@ -1 +1 @@\n-old\n+combined',
      truncated: false,
    );
  }

  @override
  Future<void> stageWorkspaceFile({
    required String workspaceId,
    required String relativePath,
    required bool stage,
  }) async {
    stages.add((relativePath, stage));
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

Future<GlobalKey<NavigatorState>> _mount(
  WidgetTester tester,
  _Host host,
  Widget page,
) async {
  tester.view.physicalSize = const Size(320, 740);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  final catalog = FakeTerminalClient();
  addTearDown(catalog.dispose);
  final navigator = GlobalKey<NavigatorState>();
  final observer = AleraRouteObserver();
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        hostConnectionControllerProvider.overrideWith2(
          (_) => _Connection(host),
        ),
        workspaceClientProvider('host').overrideWith((_) async => catalog),
      ],
      child: MaterialApp(
        navigatorKey: navigator,
        navigatorObservers: [observer],
        theme: buildAleraMobileDarkTheme().copyWith(
          platform: TargetPlatform.android,
        ),
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(1.25)),
          child: AleraEdgeBackNavigation(
            navigatorKey: navigator,
            routeObserver: observer,
            child: child!,
          ),
        ),
        home: const Scaffold(body: Text('Home')),
      ),
    ),
  );
  await tester.pumpAndSettle();
  unawaited(
    navigator.currentState!.push<void>(MaterialPageRoute(builder: (_) => page)),
  );
  await tester.pumpAndSettle();
  return navigator;
}

Future<void> _tap(WidgetTester tester, Finder finder) async {
  if (finder.evaluate().isEmpty &&
      find.byType(ListView).evaluate().length == 1) {
    final scrollable = find
        .descendant(
          of: find.byType(ListView),
          matching: find.byType(Scrollable),
        )
        .first;
    final position = tester.state<ScrollableState>(scrollable).position;
    position.jumpTo(position.minScrollExtent);
    await tester.pumpAndSettle();
    await tester.scrollUntilVisible(finder, 160, scrollable: scrollable);
  }
  await tester.ensureVisible(finder);
  await tester.pumpAndSettle();
  await tester.tap(finder);
  await tester.pumpAndSettle();
}

Future<void> _edge(WidgetTester tester, {bool right = false}) async {
  final width = tester.view.physicalSize.width / tester.view.devicePixelRatio;
  final direction = right ? -1.0 : 1.0;
  final gesture = await tester.startGesture(Offset(right ? width - 4 : 4, 240));
  await gesture.moveBy(Offset(direction * 40, 0));
  await tester.pump();
  await gesture.moveBy(Offset(direction * 110, 0));
  await tester.pump();
  expect(
    find.byWidgetPredicate(
      (w) => w is Container && w.constraints?.maxWidth == 38,
    ),
    findsOneWidget,
  );
  await gesture.up();
  await tester.pumpAndSettle();
}

const _browser = WorkspaceDirectoryBrowserScreen(
  hostId: 'host',
  workspaceId: 'workspace',
  workspaceName: 'Alera project',
);
const _status = WorkspaceGitStatusScreen(
  hostId: 'host',
  workspaceId: 'workspace',
  workspaceName: 'Alera project',
);

void main() {
  testWidgets(
    'narrow Explorer exposes actions, breadcrumbs and both edge back gestures',
    (tester) async {
      final host = _Host();
      final navigator = await _mount(tester, host, _browser);
      expect(find.text('Alera project').hitTestable(), findsOneWidget);
      expect(find.text('Find file').hitTestable(), findsOneWidget);
      expect(find.text('Find text').hitTestable(), findsOneWidget);
      expect(find.text('New text file').hitTestable(), findsOneWidget);
      expect(find.text('Recoverable files'), findsNothing);
      await _tap(tester, find.byKey(const ValueKey('src')));
      await _tap(tester, find.byKey(const ValueKey('src/nested')));
      expect(
        find.byKey(const ValueKey('folder-crumb-src/nested')),
        findsOneWidget,
      );
      expect(host.directories.last, ('src/nested', false));
      expect(navigator.currentState!.canPop(), isTrue);
      await _edge(tester, right: true);
      expect(host.directories.last, ('src', false));
      expect(find.byType(WorkspaceDirectoryBrowserScreen), findsOneWidget);
      await _edge(tester);
      expect(host.directories.last, ('', false));
      await _tap(tester, find.byKey(const ValueKey('src')));
      await _tap(tester, find.byKey(const ValueKey('src/nested')));
      await _tap(tester, find.byKey(const ValueKey('folder-crumb-src')));
      expect(host.directories.last, ('src', false));
      await _tap(tester, find.byTooltip('File browser options'));
      await _tap(tester, find.text('Show hidden files'));
      expect(host.directories.last, ('src', true));
      await _tap(tester, find.text('Files'));
      expect(host.directories.last, ('', true));
      await _edge(tester);
      expect(find.text('Home'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'Quick Open hides stale matches during debounce and stays above keyboard',
    (tester) async {
      tester.view.physicalSize = const Size(320, 640);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      addTearDown(tester.view.resetViewInsets);
      final pending =
          <String, Completer<List<MobileWorkspaceQuickOpenMatch>>>{};
      final stopped = <String>[];
      String? selected;
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Builder(
              builder: (context) => TextButton(
                onPressed: () async {
                  selected = await showWorkspaceFilePickerSheet(
                    context,
                    start: () async => const MobileWorkspaceQuickOpenSession(
                      id: 'session',
                      indexedFileCount: 20,
                    ),
                    search: (_, query) {
                      if (query.isEmpty) {
                        return Future.value(const [
                          MobileWorkspaceQuickOpenMatch(
                            relativePath: 'initial.dart',
                            score: 1,
                          ),
                        ]);
                      }
                      return (pending[query] =
                              Completer<List<MobileWorkspaceQuickOpenMatch>>())
                          .future;
                    },
                    stop: (session) async {
                      stopped.add(session.id);
                    },
                  );
                },
                child: const Text('Open'),
              ),
            ),
          ),
        ),
      );
      await _tap(tester, find.text('Open'));
      expect(find.text('initial.dart').hitTestable(), findsOneWidget);
      final field = find.byType(TextField);
      await tester.enterText(field, 'old');
      await tester.pump(const Duration(milliseconds: 200));
      expect(find.text('initial.dart'), findsNothing);
      expect(pending.containsKey('old'), isTrue);
      await tester.enterText(field, 'new');
      await tester.pump();
      pending['old']!.complete(const [
        MobileWorkspaceQuickOpenMatch(relativePath: 'stale.dart', score: 1),
      ]);
      await tester.pump(const Duration(milliseconds: 200));
      expect(find.text('stale.dart'), findsNothing);
      expect(pending.containsKey('new'), isTrue);
      tester.view.viewInsets = const FakeViewPadding(bottom: 240);
      pending['new']!.complete(const [
        MobileWorkspaceQuickOpenMatch(relativePath: 'current.dart', score: 1),
      ]);
      await tester.pumpAndSettle();
      expect(find.byTooltip('Clear file search').hitTestable(), findsOneWidget);
      expect(find.text('current.dart').hitTestable(), findsOneWidget);
      expect(
        tester.getBottomRight(find.text('current.dart')).dy,
        lessThan(400),
      );
      await _tap(tester, find.text('current.dart'));
      expect(selected, 'current.dart');
      expect(stopped, ['session']);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'source control direct controls and exact staged, unstaged and untracked patches',
    (tester) async {
      final host = _Host();
      final navigator = await _mount(tester, host, _status);
      final staged = find.byKey(const ValueKey(('staged', 'src/main.dart')));
      final changes = find.byKey(const ValueKey(('changes', 'src/main.dart')));
      final untracked = find.byKey(const ValueKey(('changes', 'new.txt')));
      await _tap(tester, staged);
      expect(host.areas.last, (
        'src/main.dart',
        MobileGitDiffArea.staged,
        false,
      ));
      expect(find.text('Staged'), findsOneWidget);
      await _tap(tester, find.byTooltip('Show full file'));
      expect(host.areas.last, (
        'src/main.dart',
        MobileGitDiffArea.staged,
        true,
      ));
      navigator.currentState!.pop();
      await tester.pumpAndSettle();
      await _tap(tester, changes);
      expect(host.areas.last, (
        'src/main.dart',
        MobileGitDiffArea.unstaged,
        false,
      ));
      navigator.currentState!.pop();
      await tester.pumpAndSettle();
      await _tap(tester, untracked);
      expect(host.areas.last, ('new.txt', MobileGitDiffArea.untracked, false));
      navigator.currentState!.pop();
      await tester.pumpAndSettle();
      await _tap(tester, find.byTooltip('Stage src/main.dart'));
      expect(find.text('Stage file changes?'), findsOneWidget);
      await _tap(tester, find.text('Cancel'));
      expect(host.stages, isEmpty);
      await _tap(tester, find.byTooltip('Unstage src/main.dart'));
      await _tap(tester, find.widgetWithText(FilledButton, 'Unstage'));
      expect(host.stages, [('src/main.dart', false)]);
      expect(host.combinedReads, 0);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'bad scoped reply never shows combined patch, old Host is labeled',
    (tester) async {
      final host = _Host()..wrongArea = true;
      final navigator = await _mount(tester, host, _status);
      final staged = find.byKey(const ValueKey(('staged', 'src/main.dart')));
      await _tap(tester, staged);
      expect(find.textContaining('Unable to load Git diff'), findsOneWidget);
      expect(find.byType(MobileGitPatchView), findsNothing);
      expect(host.combinedReads, 0);
      host.scoped = false;
      navigator.currentState!.pop();
      await tester.pumpAndSettle();
      final legacyNotice = find.textContaining(
        'This Host shows combined changes',
      );
      final scrollable = find
          .descendant(
            of: find.byType(ListView),
            matching: find.byType(Scrollable),
          )
          .first;
      tester.state<ScrollableState>(scrollable).position.jumpTo(0);
      await tester.pumpAndSettle();
      expect(legacyNotice.hitTestable(), findsOneWidget);
      expect(legacyNotice, findsOneWidget);
      await _tap(tester, staged);
      expect(host.combinedReads, 1);
      expect(find.text('Combined diff · HEAD vs working tree'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('new content search stays busy when old request completes', (
    tester,
  ) async {
    final pending = <String, Completer<MobileWorkspaceContentSearchResult>>{};
    await tester.pumpWidget(
      MaterialApp(
        home: WorkspaceContentSearchScreen(
          search: (query, _) =>
              (pending[query] = Completer<MobileWorkspaceContentSearchResult>())
                  .future,
          openHit: (_) async {},
          quickOpen: () async {},
        ),
      ),
    );
    final field = find.byType(TextField);
    final submit = find.byTooltip('Search workspace');
    await tester.enterText(field, 'old');
    await tester.pump();
    await tester.tap(submit);
    await tester.pump();
    await tester.enterText(field, 'new');
    await tester.pump();
    await tester.tap(submit);
    await tester.pump();
    const empty = MobileWorkspaceContentSearchResult(
      items: [],
      scannedFiles: 2,
      skippedFiles: 0,
      limited: false,
    );
    pending['old']!.complete(empty);
    await tester.pump();
    final button = find.byWidgetPredicate(
      (widget) => widget is IconButton && widget.tooltip == 'Search workspace',
    );
    expect(tester.widget<IconButton>(button).onPressed, isNull);
    pending['new']!.complete(empty);
    await tester.pumpAndSettle();
    expect(tester.widget<IconButton>(button).onPressed, isNotNull);
    await _tap(tester, find.byTooltip('Clear text search'));
    expect(tester.widget<TextField>(field).controller!.text, isEmpty);
    expect(tester.takeException(), isNull);
  });
}
