import 'dart:async';

import 'package:alera/src/features/workbench/application/web_preview_browser.dart';
import 'package:alera/src/features/workbench/application/web_preview_file_watch.dart';
import 'package:alera/src/features/workbench/application/web_preview_files.dart';
import 'package:alera/src/features/workbench/application/workbench_providers.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/features/workbench/presentation/workbench_cover_scope.dart';
import 'package:alera/src/features/workbench/presentation/workspace_web_preview_surface.dart';
import 'package:alera/src/rust/api/workspace_files.dart' as native;
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

class _Browser implements WebPreviewBrowser {
  _Browser({this.problem});
  final WebPreviewUnavailable? problem;
  final calls = <String>[];
  late ValueChanged<String> onServed;

  @override
  final ValueNotifier<WebPreviewPage> page = ValueNotifier(
    const WebPreviewPage(),
  );

  @override
  Future<void> open({
    required WebPreviewFiles files,
    required ValueChanged<String> onServed,
  }) async {
    if (problem case final problem?) throw problem;
    this.onServed = onServed;
    calls.add('open');
  }

  @override
  Future<void> showFile(String path) async => calls.add('file $path');

  @override
  Future<void> showAddress(Uri address) async => calls.add('show $address');

  @override
  Future<void> goBack() async => calls.add('back');

  @override
  Future<void> goForward() async => calls.add('forward');

  @override
  Future<void> reload() async => calls.add('reload');

  @override
  Future<void> close() async => calls.add('close');

  @override
  Widget build(BuildContext context) => const Text('the page');
}

class _Files extends WorkspaceFileService {
  final events =
      StreamController<native.WorkspaceExplorerWatchBatch>.broadcast();
  final watched = <List<String>>[];
  int starts = 0;
  int stops = 0;

  void changed(List<String> paths) => events.add(
    native.WorkspaceExplorerWatchBatch(
      directoryRelativePaths: const [],
      changedRelativePaths: paths,
      coalescedEventCount: paths.length,
    ),
  );

  @override
  Future<native.WorkspaceExplorerWatcherHandle> startExplorerWatcher({
    required String workspacePath,
  }) async {
    starts++;
    return const native.WorkspaceExplorerWatcherHandle(id: 'watcher');
  }

  @override
  Future<void> updateExplorerWatcher({
    required native.WorkspaceExplorerWatcherHandle handle,
    required List<String> watchedRelativePaths,
  }) async => watched.add(watchedRelativePaths);

  @override
  Stream<native.WorkspaceExplorerWatchBatch> watchExplorerEvents({
    required native.WorkspaceExplorerWatcherHandle handle,
  }) => events.stream;

  @override
  Future<void> stopExplorerWatcher({
    required native.WorkspaceExplorerWatcherHandle handle,
  }) async => stops++;
}

final _workspace = Workspace(
  id: 'workspace',
  projectId: 'project',
  name: 'Project',
  path: '/workspace',
  createdAt: DateTime.utc(2026),
  updatedAt: DateTime.utc(2026),
  kind: .main,
  status: .active,
);

WorkspaceTabRecord _tab(String value, {String source = 'url'}) =>
    WorkspaceTabRecord(
      id: 'tab',
      workspaceId: 'workspace',
      kind: .webPreview,
      title: 'Preview',
      createdAt: .utc(2026),
      updatedAt: .utc(2026),
      payload: {'source': source, 'value': value},
    );

void main() {
  late List<_Browser> browsers;
  WebPreviewUnavailable? problem;
  late PageStorageBucket bucket;
  late _Files files;

  setUp(() {
    files = _Files();
    browsers = [];
    bucket = PageStorageBucket();
    problem = null;
  });

  Future<void> show(
    WidgetTester tester,
    WorkspaceTabRecord? tab, {
    bool covered = false,
  }) async {
    await tester.pumpWidget(
      ProviderScope(
        overrides: [workspaceFileServiceProvider.overrideWithValue(files)],
        child: MaterialApp(
          home: Scaffold(
            body: PageStorage(
              bucket: bucket,
              child: WorkbenchCoverScope(
                covered: covered,
                pinned: const SizedBox.shrink(),
                child: tab == null
                    ? const SizedBox.shrink()
                    : WorkspaceWebPreviewSurface(
                        workspace: _workspace,
                        tab: tab,
                        onOpenEditorTab: (_) {},
                        createBrowser: () {
                          final browser = _Browser(problem: problem);
                          browsers.add(browser);
                          return browser;
                        },
                      ),
              ),
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    await tester.pump();
  }

  testWidgets('an address opens, and the buttons follow the page', (
    tester,
  ) async {
    await show(tester, _tab('http://localhost:3000/'));
    final browser = browsers.single;
    expect(browser.calls, ['open', 'show http://localhost:3000/']);
    expect(find.text('the page'), findsOneWidget);
    expect(find.text('http://localhost:3000/'), findsOneWidget);
    expect(find.byKey(const ValueKey('web-preview-source')), findsNothing);

    await tester.tap(find.byKey(const ValueKey('web-preview-back')));
    expect(browser.calls, isNot(contains('back')));

    browser.page.value = WebPreviewPage(
      address: Uri.parse('http://localhost:3000/next'),
      canGoBack: true,
    );
    await tester.pump();
    expect(find.text('http://localhost:3000/next'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('web-preview-back')));
    await tester.tap(find.byKey(const ValueKey('web-preview-reload')));
    expect(browser.calls, containsAllInOrder(['back', 'reload']));
  });

  testWidgets('a page that cannot be seen holds no browser', (tester) async {
    final tab = _tab('https://alera.test/');
    await show(tester, tab);
    browsers.single.page.value = WebPreviewPage(
      address: Uri.parse('https://alera.test/deep'),
    );
    await tester.pump();

    await show(tester, tab, covered: true);
    expect(browsers.single.calls.last, 'close');

    await show(tester, tab);
    expect(browsers, hasLength(2));
    expect(browsers.last.calls, ['open', 'show https://alera.test/deep']);

    await show(tester, null);
    expect(browsers.last.calls.last, 'close');
    // Another tab was in front in the meantime.
    await show(tester, tab);
    expect(browsers.last.calls, ['open', 'show https://alera.test/deep']);
  });

  testWidgets('another address of the tab is loaded in the same browser', (
    tester,
  ) async {
    await show(tester, _tab('https://alera.test/'));
    await show(tester, _tab('https://other.test/'));
    expect(browsers.single.calls.last, 'show https://other.test/');
  });

  testWidgets('a missing component says so and offers the browser', (
    tester,
  ) async {
    problem = const WebPreviewUnavailable(.componentMissing);
    await show(tester, _tab('https://alera.test/'));
    expect(find.textContaining('WebView2 Runtime'), findsOneWidget);
    expect(find.text('Open in Default Browser'), findsOneWidget);
    expect(find.text('the page'), findsNothing);
  });

  testWidgets('a tab with something not allowed loads nothing', (tester) async {
    await show(tester, _tab('file:///etc/passwd'));
    await show(tester, _tab('../secret.html', source: 'file'));
    expect(browsers, isEmpty);
    expect(find.textContaining('names nothing Alera can show'), findsOneWidget);
  });

  testWidgets('a page that ended starts again on request', (tester) async {
    await show(tester, _tab('https://alera.test/'));
    browsers.single.page.value = const WebPreviewPage(
      stopped: true,
      failure: 'crashed',
    );
    await tester.pump();
    expect(find.text('The Page Stopped'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('web-preview-reload')));
    await tester.pump();
    await tester.pump();
    expect(browsers, hasLength(2));
    expect(browsers.first.calls.last, 'close');
  });

  testWidgets('saving a file renews only a page of the workspace', (
    tester,
  ) async {
    await show(tester, _tab('https://alera.test/'));
    final browser = browsers.single;
    browser.onServed('site/index.html');
    browser.page.value = WebPreviewPage(
      address: Uri.parse('https://resource-1.webview.invalid/site/index.html'),
      file: 'site/index.html',
    );
    await tester.pump();
    files.changed(['site/index.html']);
    await tester.pump(const Duration(seconds: 1));
    expect(browser.calls.where((call) => call == 'reload'), hasLength(1));

    browser.page.value = WebPreviewPage(
      address: Uri.parse('https://alera.test/form'),
    );
    await tester.pump();
    files.changed(['site/index.html']);
    await tester.pump(const Duration(seconds: 1));
    expect(browser.calls.where((call) => call == 'reload'), hasLength(1));
  });

  testWidgets('saving a file the page read renews it once', (tester) async {
    var changes = 0;
    final watch = WebPreviewFileWatch(
      files: files,
      workspacePath: '/workspace',
      onChanged: () => changes++,
    );
    watch
      ..add('site/index.html')
      ..add('site/app.js')
      ..add('top.css');
    await tester.pump();
    expect(files.starts, 1);
    expect(files.watched.last, ['site', '']);

    final changed = files.changed;
    changed(['site/other.js']);
    await tester.pump(const Duration(seconds: 1));
    expect(changes, 0);
    changed(['site/app.js']);
    changed(['site/index.html']);
    await tester.pump(const Duration(seconds: 1));
    expect(changes, 1);
    changed(['']);
    await tester.pump(const Duration(seconds: 1));
    expect(changes, 2);

    changed(['top.css']);
    unawaited(watch.close());
    // Cancelling a subscription completes outside the clock of the test.
    await tester.runAsync(() => Future<void>.delayed(Duration.zero));
    await tester.pump(const Duration(seconds: 1));
    expect(changes, 2);
    expect(files.stops, 1);
  });
}
