import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/app/app_navigation.dart';
import 'package:alera_mobile/src/app/edge_back_navigation.dart';
import 'package:alera_mobile/src/app/theme/alera_theme.dart';
import 'package:alera_mobile/src/features/quotas/application/agent_quota_controller.dart';
import 'package:alera_mobile/src/features/quotas/domain/quota_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_content_search_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_directory_browser_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_status_screen.dart';
import 'package:crypto/crypto.dart' as crypto;
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:xterm2/xterm.dart';

import 'support/fake_terminal_client.dart';

String _hash(String text) =>
    crypto.sha256.convert(utf8.encode(text)).toString();

/// The same fake authenticated runtime owns all five panel surfaces and PTY.
/// Unknown capabilities are not advertised; unexpected requests must fail.
class _PanelHost extends FakeTerminalClient implements MobileRuntimeClient {
  final directories = <String>[];
  int gitReads = 0;
  int searchReads = 0;
  int saves = 0;
  int quotaReads = 0;
  int forcedQuotaReads = 0;
  String content = 'needle\n';

  @override
  bool get isConnectionUsable => true;

  @override
  bool get supportsAgentQuotas => true;

  @override
  Future<QuotaSnapshotState> fetchAgentQuotas({
    bool forceRefresh = false,
  }) async {
    quotaReads++;
    if (forceRefresh) forcedQuotaReads++;
    return QuotaSnapshotState(
      snapshots: [
        QuotaSnapshot(
          provider: 'codex',
          accountId: 'default',
          displayName: 'Codex',
          status: 'ok',
          updatedAt: DateTime.now().toUtc(),
          error: null,
          windows: const [
            QuotaMeter(
              label: '5h',
              usedPercent: 40,
              resetsAt: null,
              resetDescription: null,
            ),
          ],
          buckets: const [],
        ),
      ],
      environment: const {},
      fetchedAt: DateTime.now().toUtc(),
    );
  }

  @override
  bool get supportsCodexWorkspaceFiles => true;
  @override
  bool get supportsWorkspaceDirectoryBrowse => true;
  @override
  bool get supportsWorkspaceFilenameCursor => false;
  @override
  bool get supportsWorkspaceGitStatus => true;
  @override
  bool get supportsWorkingTreeReadingDiff => false;
  @override
  bool get supportsWorkspaceGitPartialStage => false;
  @override
  bool get supportsWorkspaceGitHostedReview => false;
  @override
  bool get supportsWorkspaceContentSearch => true;
  @override
  bool get supportsWorkspaceTextEdit => true;

  @override
  Future<MobileWorkspaceDirectoryPage> listWorkspaceDirectory({
    required String workspaceId,
    String relativePath = '',
    int offset = 0,
    int limit = 100,
    bool showHidden = false,
    MobileWorkspaceDirectoryView? view,
  }) async {
    expect(workspaceId, 'workspace-1');
    directories.add(relativePath);
    final name = switch (relativePath) {
      '' => 'src',
      'src' => 'nested',
      'src/nested' => 'leaf.dart',
      _ => throw StateError('Unexpected directory'),
    };
    return MobileWorkspaceDirectoryPage(
      items: [
        MobileWorkspaceDirectoryEntry(
          name: name,
          relativePath: relativePath.isEmpty ? name : '$relativePath/$name',
          isDirectory: relativePath != 'src/nested',
          sizeBytes: utf8.encode(content).length,
        ),
      ],
      nextOffset: 1,
      hasMore: false,
    );
  }

  @override
  Future<MobileWorkspaceGitStatus> loadWorkspaceGitStatus(
    String workspaceId, {
    bool initial = false,
  }) async {
    expect(workspaceId, 'workspace-1');
    gitReads++;
    return MobileWorkspaceGitStatus(
      items: [
        MobileWorkspaceGitStatusEntry(
          relativePath: saves == 0 ? 'src/main.dart' : 'src/nested/leaf.dart',
          status: 'modified',
          unstaged: true,
        ),
      ],
      truncated: false,
    );
  }

  @override
  Future<MobileWorkspaceContentSearchResult> searchWorkspaceContent({
    required String workspaceId,
    required String query,
    bool caseSensitive = false,
  }) async {
    expect(workspaceId, 'workspace-1');
    searchReads++;
    final lines = content.split('\n');
    return MobileWorkspaceContentSearchResult(
      items: [
        for (var i = 0; i < lines.length; i++)
          if (lines[i].startsWith(query))
            MobileWorkspaceContentHit(
              relativePath: 'src/nested/leaf.dart',
              line: i + 1,
              column: 1,
              before: '',
              matched: query,
              after: lines[i].substring(query.length),
              textSha256: _hash(content),
            ),
      ],
      scannedFiles: 1,
      skippedFiles: 0,
      limited: false,
    );
  }

  @override
  Future<MobileWorkspaceFileRange> readWorkspaceFile({
    required String workspaceId,
    required String relativePath,
    String? cwd,
    int offset = 0,
    int length = maxMobileWorkspaceFileRangeBytes,
  }) async {
    expect(workspaceId, 'workspace-1');
    expect(relativePath, 'src/nested/leaf.dart');
    final bytes = utf8.encode(content);
    final end = (offset + length).clamp(0, bytes.length);
    return MobileWorkspaceFileRange(
      relativePath: relativePath,
      offset: offset,
      nextOffset: end,
      totalBytes: bytes.length,
      mimeType: 'text/plain',
      isText: true,
      bytes: bytes.sublist(offset, end),
    );
  }

  @override
  Future<MobileWorkspaceTextSaveResult> saveWorkspaceText({
    required String workspaceId,
    required String relativePath,
    required String expectedSha256,
    required String text,
  }) async {
    expect(workspaceId, 'workspace-1');
    expect(relativePath, 'src/nested/leaf.dart');
    expect(expectedSha256, _hash(content));
    saves++;
    content = text;
    return MobileWorkspaceTextSaveResult(
      relativePath: relativePath,
      sha256: _hash(text),
      sizeBytes: utf8.encode(text).length,
    );
  }

  @override
  dynamic noSuchMethod(Invocation invocation) {
    if (invocation.isGetter &&
        invocation.memberName.toString().startsWith('Symbol("supports')) {
      return false;
    }
    return super.noSuchMethod(invocation);
  }
}

class _Connection extends HostConnectionController {
  _Connection(this.client);
  final MobileRuntimeClient client;
  @override
  Future<MobileRuntimeClient> build(String hostId) async => client;
}

Future<void> _mount(WidgetTester tester, _PanelHost host) async {
  tester.view.physicalSize = const Size(320, 740);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  addTearDown(tester.view.resetViewInsets);
  addTearDown(host.dispose);
  final navigator = GlobalKey<NavigatorState>();
  final observer = AleraRouteObserver();
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        hostConnectionControllerProvider.overrideWith2(
          (_) => _Connection(host),
        ),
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
        home: const Scaffold(body: Text('Workspace list')),
      ),
    ),
  );
  await tester.pumpAndSettle();
  unawaited(
    navigator.currentState!.push<void>(
      MaterialPageRoute(
        builder: (_) => const WorkspaceTabsScreen(
          hostId: 'host',
          workspace: WorkspaceSummary(
            id: 'workspace-1',
            projectId: 'project-1',
            name: 'Workspace',
            path: '/repo',
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

Future<void> _tap(WidgetTester tester, Finder finder) async {
  if (finder.hitTestable().evaluate().isEmpty) {
    await tester.ensureVisible(finder);
    await tester.pumpAndSettle();
  }
  expect(finder.hitTestable(), findsOneWidget, reason: 'target: $finder');
  await tester.tap(finder);
  await tester.pumpAndSettle();
  expect(tester.takeException(), isNull);
}

Future<void> _page(WidgetTester tester, String name) =>
    _tap(tester, find.byKey(ValueKey('workspace-panel-$name')));

Future<void> _open(WidgetTester tester) async {
  await tester.timedDragFrom(
    const Offset(316, 310),
    const Offset(-170, 0),
    const Duration(milliseconds: 400),
  );
  await tester.pumpAndSettle();
  expect(tester.takeException(), isNull);
}

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  testWidgets(
    'real Files Git Search pages retain state at 320dp and 125 percent text',
    (tester) async {
      final host = _PanelHost()..tabs = [fakeTab(id: 'a', title: 'Terminal')];
      await _mount(tester, host);
      final termFinder = find.byType(TerminalView);
      final parser = tester.widget<TerminalView>(termFinder).terminal;
      final size = tester.getSize(termFinder);
      final attachCount = host.attachments.length;
      await _open(tester);
      expect(find.byType(WorkspaceDirectoryBrowserScreen), findsOneWidget);
      expect(
        find.byKey(const ValueKey('directory-inline-name-filter')),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('directory-content-search')),
        findsNothing,
      );
      expect(find.byKey(const ValueKey('directory-quick-open')), findsNothing);
      await _tap(tester, find.text('src'));
      await _tap(tester, find.text('nested'));
      expect(find.text('leaf.dart'), findsOneWidget);
      final directoryReads = host.directories.length;
      await _page(tester, 'git');
      expect(find.byType(WorkspaceGitStatusScreen), findsOneWidget);
      expect(find.text('main.dart'), findsWidgets);
      final gitReads = host.gitReads;
      await _page(tester, 'search');
      expect(find.byType(WorkspaceContentSearchScreen), findsOneWidget);
      final field = find.widgetWithText(TextField, 'Find text across files');
      tester.view.viewInsets = const FakeViewPadding(bottom: 260);
      await tester.pumpAndSettle();
      await tester.enterText(field, 'needle');
      await tester.pump();
      await _tap(tester, find.byTooltip('Search workspace'));
      expect(host.searchReads, 1);
      expect(tester.getSize(termFinder), size);
      final navigation = find.byKey(
        const ValueKey('workspace-panel-navigation'),
      );
      expect(tester.getBottomLeft(navigation).dy, lessThanOrEqualTo(480));
      expect(navigation.hitTestable(), findsOneWidget);
      tester.view.resetViewInsets();
      await tester.pumpAndSettle();
      await _page(tester, 'files');
      expect(find.text('leaf.dart'), findsOneWidget);
      expect(host.directories, hasLength(directoryReads));
      await _page(tester, 'git');
      expect(host.gitReads, gitReads);
      await _page(tester, 'search');
      expect(tester.widget<TextField>(field).controller!.text, 'needle');
      expect(host.searchReads, 1);
      await _tap(tester, find.byTooltip('Close workspace panel'));
      expect(tester.widget<TerminalView>(termFinder).terminal, same(parser));
      expect(host.attachments, hasLength(attachCount));
      await _open(tester);
      expect(tester.widget<TextField>(field).controller!.text, 'needle');
      await _page(tester, 'files');
      expect(find.text('leaf.dart'), findsOneWidget);
      expect(host.directories, hasLength(directoryReads));
      expect(host.attachments, hasLength(attachCount));
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('Every page shares one bar with the panel buttons', (
    tester,
  ) async {
    final host = _PanelHost()..tabs = [fakeTab(id: 'a', title: 'Terminal')];
    await _mount(tester, host);
    await _open(tester);
    final top = tester
        .getTopLeft(find.byKey(const ValueKey('workspace-side-panel')))
        .dy;
    for (final name in ['files', 'git', 'search', 'tabs', 'quotas']) {
      await _page(tester, name);
      for (final label in ['Terminal Quick Keys', 'Close workspace panel']) {
        final button = find.byTooltip(label).hitTestable();
        expect(button, findsOneWidget, reason: '$name: $label');
        expect(tester.getTopLeft(button).dy - top, lessThan(48), reason: name);
      }
    }

    await _page(tester, 'files');
    expect(find.text('New text file'), findsNothing);
    await _tap(tester, find.text('src'));
    // The bar's own button opens the parent, so no row repeats it.
    expect(find.text('..'), findsNothing);
    await _tap(tester, find.byTooltip('Folder actions'));
    expect(find.text('Select items'), findsOneWidget);
    expect(find.text('Close file browser'), findsNothing);
  });

  testWidgets('Quotas page shows host quotas and stops polling while hidden', (
    tester,
  ) async {
    final host = _PanelHost()..tabs = [fakeTab(id: 'a', title: 'Terminal')];
    await _mount(tester, host);
    await _open(tester);
    expect(host.quotaReads, 0);

    await _page(tester, 'quotas');
    expect(find.text('60%'), findsOneWidget);
    expect(host.quotaReads, 1);

    await _tap(tester, find.byTooltip('Refresh Quotas'));
    expect(host.forcedQuotaReads, 1);

    var reads = host.quotaReads;
    await tester.pump(mobileQuotaRefreshInterval);
    await tester.pumpAndSettle();
    expect(host.quotaReads, greaterThan(reads));

    await _page(tester, 'files');
    reads = host.quotaReads;
    await tester.pump(mobileQuotaRefreshInterval * 3);
    await tester.pumpAndSettle();
    expect(host.quotaReads, reads);

    await _page(tester, 'quotas');
    expect(host.quotaReads, reads + 1);
    expect(find.text('60%'), findsOneWidget);

    await _tap(tester, find.byTooltip('Close workspace panel'));
    reads = host.quotaReads;
    await tester.pump(mobileQuotaRefreshInterval * 3);
    await tester.pumpAndSettle();
    expect(host.quotaReads, reads);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'reviewed search replacement refreshes retained Files and Git once',
    (tester) async {
      final host = _PanelHost()..tabs = [fakeTab(id: 'a', title: 'Terminal')];
      await _mount(tester, host);
      final termFinder = find.byType(TerminalView);
      final parser = tester.widget<TerminalView>(termFinder).terminal;
      final attachCount = host.attachments.length;
      await _open(tester);
      await _tap(tester, find.text('src'));
      await _tap(tester, find.text('nested'));
      await _page(tester, 'git');
      expect(find.text('main.dart'), findsWidgets);
      await _page(tester, 'search');
      await tester.enterText(
        find.widgetWithText(TextField, 'Find text across files'),
        'needle',
      );
      await tester.pump();
      await _tap(tester, find.byTooltip('Search workspace'));
      final dirsBefore = host.directories.length;
      final gitBefore = host.gitReads;
      expect(find.byTooltip('Preview replacements'), findsOneWidget);
      await _tap(tester, find.byTooltip('Preview replacements'));
      expect(find.text('Replace preview'), findsOneWidget);
      await tester.enterText(
        find.byKey(const ValueKey('workspace-replace-literal')),
        'updated',
      );
      await _tap(tester, find.text('Select all loaded'));
      await _tap(tester, find.text('Preview selected replacements'));
      expect(host.saves, 0);
      await _tap(tester, find.text('Apply verified replacements'));
      expect(host.saves, 0);
      await _tap(tester, find.text('Apply'));
      expect(host.content, 'updated\n');
      expect(host.saves, 1);
      await tester.pageBack();
      await tester.pumpAndSettle();
      expect(find.byType(WorkspaceContentSearchScreen), findsOneWidget);
      expect(host.directories, hasLength(dirsBefore));
      expect(host.gitReads, gitBefore);
      await _page(tester, 'files');
      expect(find.text('leaf.dart'), findsOneWidget);
      expect(host.directories, hasLength(dirsBefore + 1));
      expect(host.directories.last, 'src/nested');
      await _page(tester, 'git');
      expect(find.text('leaf.dart'), findsWidgets);
      expect(host.gitReads, gitBefore + 1);
      await _page(tester, 'files');
      expect(host.directories, hasLength(dirsBefore + 1));
      await _page(tester, 'git');
      expect(host.gitReads, gitBefore + 1);
      await _tap(tester, find.byTooltip('Close workspace panel'));
      expect(tester.widget<TerminalView>(termFinder).terminal, same(parser));
      expect(host.attachments, hasLength(attachCount));
      expect(tester.takeException(), isNull);
    },
  );
}
