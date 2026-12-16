import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_browse_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_preview_reader.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_directory_browser_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_viewer_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';

import 'mobile_workspace_entry_details_test.dart' as details_sample;

MobileWorkspaceDirectoryEntry _entry(String path, {bool folder = false}) =>
    MobileWorkspaceDirectoryEntry(
      name: path.split('/').last,
      relativePath: path,
      isDirectory: folder,
      sizeBytes: folder ? 0 : 10,
    );

MobileWorkspaceDirectoryPage _page(
  List<MobileWorkspaceDirectoryEntry> entries, {
  int offset = 0,
  bool more = false,
}) => MobileWorkspaceDirectoryPage(
  items: entries,
  nextOffset: offset + entries.length,
  hasMore: more,
);

class _Client implements MobileRuntimeClient {
  @override
  bool get supportsWorkspaceDirectoryBrowse => true;
  @override
  bool get supportsWorkspaceFilenameCursor => false;
  @override
  bool get supportsWorkspaceUpload => false;
  @override
  bool get supportsWorkspaceZip => false;
  @override
  bool get supportsWorkspaceZipCreate => false;
  @override
  bool get supportsWorkspaceEntryDetails => false;
  @override
  bool get supportsDesktopNavigation => false;
  @override
  bool get supportsNestedGitScope => false;
  @override
  bool get supportsNestedGitStash => false;
  final folderReads = <(String, int, bool)>[];
  final fileReads = <String>[];
  Completer<MobileWorkspaceDirectoryPage>? pendingRoot;
  Completer<MobileWorkspaceDirectoryPage>? pendingNext;
  bool delayNext = false;
  bool failNext = false;
  Completer<MobileWorkspaceFileRange>? pendingFile;
  bool delayRoot = false;
  bool delayFile = false;
  Completer<void>? directoryGate;
  String? gatedDirectory;
  String body = 'original file contents';
  final entries = <MobileWorkspaceDirectoryEntry>[
    for (var i = 0; i < 100; i++)
      if (i == 12) _entry('src', folder: true) else _entry('file-$i.txt'),
  ];

  @override
  bool get supportsWorkspaceContentSearch => false;
  @override
  bool get supportsWorkspaceDirectoryView => false;
  @override
  bool get supportsWorkspaceImagePreview => false;
  @override
  bool get supportsWorkspaceMediaPreview => false;
  @override
  bool get supportsWorkspaceTextCreate => false;
  bool createEnabled = false;
  final createdFolders = <String>[];

  @override
  bool get supportsWorkspaceDirectoryCreate => createEnabled;

  @override
  Future<String> createWorkspaceDirectory({
    required String workspaceId,
    required String relativeDirectory,
    required String name,
  }) async {
    if (name == 'existing') throw StateError('A folder already exists');
    final path = relativeDirectory.isEmpty ? name : '$relativeDirectory/$name';
    createdFolders.add(path);
    entries[0] = _entry(path, folder: true);
    return path;
  }

  @override
  bool get supportsWorkspaceTextEdit => true;
  @override
  bool get supportsWorkspaceTextRename => true;
  @override
  bool get supportsWorkspaceRegularRename => false;
  @override
  bool get supportsWorkspaceRegularMove => false;
  @override
  bool get supportsWorkspaceRegularCopy => false;
  @override
  bool get supportsWorkspaceDirectoryRelocate => false;
  @override
  bool get supportsWorkspaceDirectoryCopy => false;
  @override
  bool get supportsWorkspaceTextMove => true;
  @override
  bool get supportsWorkspaceTextTrash => false;
  @override
  bool get supportsWorkspaceNativeTrash => false;
  @override
  bool get supportsWorkspaceCrossVolumeTrash => false;
  @override
  bool get supportsWorkspaceFileDiff => false;
  @override
  bool get supportsWorkspaceGitFileHistory => false;
  @override
  bool get supportsWorkspaceGitFileCompare => false;
  @override
  bool get supportsWorkspaceGitFileLatest => false;
  @override
  bool get supportsWorkspaceGitBlame => false;

  @override
  Future<MobileWorkspaceDirectoryPage> listWorkspaceDirectory({
    required String workspaceId,
    String relativePath = '',
    int offset = 0,
    int limit = 100,
    bool showHidden = false,
    MobileWorkspaceDirectoryView? view,
  }) async {
    folderReads.add((relativePath, offset, showHidden));
    if (relativePath == gatedDirectory) await directoryGate?.future;
    if (relativePath.isEmpty && offset == 100) {
      if (delayNext) {
        return (pendingNext = Completer<MobileWorkspaceDirectoryPage>()).future;
      }
      if (failNext) throw StateError('Next page failed');
      return _page([
        for (var i = 100; i < 130; i++) _entry('file-$i.txt'),
      ], offset: 100);
    }
    if (relativePath.isEmpty && delayRoot) {
      return (pendingRoot = Completer<MobileWorkspaceDirectoryPage>()).future;
    }
    return switch (relativePath) {
      '' => _page(entries, more: true),
      'src' => _page([
        _entry('src/deep', folder: true),
        _entry('src/readme.txt'),
      ]),
      'src/deep' => _page([_entry('src/deep/nested.txt')]),
      _ => _page([]),
    };
  }

  MobileWorkspaceFileRange range(String path) {
    final bytes = utf8.encode(body);
    return MobileWorkspaceFileRange(
      relativePath: path,
      offset: 0,
      nextOffset: bytes.length,
      totalBytes: bytes.length,
      mimeType: 'text/plain',
      isText: true,
      bytes: bytes,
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
    fileReads.add(relativePath);
    if (delayFile) {
      return (pendingFile = Completer<MobileWorkspaceFileRange>()).future;
    }
    return range(relativePath);
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _ZipClient extends _Client {
  _ZipClient() {
    entries
      ..clear()
      ..addAll([_entry('src', folder: true), _entry('note.txt')]);
  }

  final reviewedRoots = <String>[];
  final archives = <String>[];

  @override
  bool get supportsWorkspaceZipCreate => true;

  @override
  Future<MobileWorkspaceDirectoryPage> listWorkspaceDirectory({
    required String workspaceId,
    String relativePath = '',
    int offset = 0,
    int limit = 100,
    bool showHidden = false,
    MobileWorkspaceDirectoryView? view,
  }) async {
    folderReads.add((relativePath, offset, showHidden));
    return _page(relativePath.isEmpty ? entries.toList() : []);
  }

  @override
  Future<WorkspaceZipCreateReview> reviewWorkspaceZipCreate({
    required String workspaceId,
    required WorkspaceZipCreateSelection selection,
    required String directory,
    required String name,
  }) async {
    reviewedRoots.addAll(selection.roots.map((entry) => entry.relativePath));
    return WorkspaceZipCreateReview.parse(
      {
        'workspaceId': workspaceId,
        'sourceDirectory': selection.directory,
        'roots': selection.requestRoots,
        'showHidden': selection.showHidden,
        'destination': selection.destination(directory, name),
        'entries': [
          for (final entry in selection.roots)
            {
              'relativePath': entry.name,
              'isDirectory': entry.isDirectory,
              'sizeBytes': entry.sizeBytes,
            },
        ],
        'entryCount': selection.roots.length,
        'expandedBytes': selection.roots.fold<int>(
          0,
          (sum, entry) => sum + entry.sizeBytes,
        ),
        'token': 'a' * 64,
      },
      workspaceId,
      selection,
      directory,
      name,
    );
  }

  @override
  Future<WorkspaceZipCreateReceipt> createWorkspaceZip({
    required WorkspaceZipCreateReview review,
  }) async {
    archives.add(review.destination);
    entries.add(
      MobileWorkspaceDirectoryEntry(
        name: review.name,
        relativePath: review.destination,
        isDirectory: false,
        sizeBytes: 150,
      ),
    );
    return WorkspaceZipCreateReceipt(
      destination: review.destination,
      sizeBytes: 150,
      sha256: 'b' * 64,
    );
  }
}

class _DetailsClient extends _Client {
  _DetailsClient() {
    entries
      ..clear()
      ..addAll([_entry('src', folder: true), _entry('note.txt')]);
  }

  final inspections = <(String, bool, bool)>[];
  Completer<WorkspaceEntryDetails>? pendingDetails;

  @override
  bool get supportsWorkspaceEntryDetails => true;

  @override
  Future<MobileWorkspaceDirectoryPage> listWorkspaceDirectory({
    required String workspaceId,
    String relativePath = '',
    int offset = 0,
    int limit = 100,
    bool showHidden = false,
    MobileWorkspaceDirectoryView? view,
  }) async {
    folderReads.add((relativePath, offset, showHidden));
    return _page(relativePath.isEmpty ? entries.toList() : []);
  }

  @override
  Future<WorkspaceEntryDetails> inspectWorkspaceEntryDetails({
    required String workspaceId,
    required MobileWorkspaceDirectoryEntry entry,
    required bool includeHidden,
    bool calculateContents = false,
  }) async {
    expect(workspaceId, 'workspace');
    inspections.add((entry.relativePath, includeHidden, calculateContents));
    if (pendingDetails != null) return pendingDetails!.future;
    return details_sample.parse(
      entry,
      details_sample.detailJson(
        entry,
        calculate: calculateContents,
        hidden: includeHidden,
      ),
      calculate: calculateContents,
      hidden: includeHidden,
    );
  }
}

class _DesktopClient extends _DetailsClient {
  final navigations = <DesktopNavigationTarget>[];
  int polls = 0;
  @override
  bool get supportsDesktopNavigation => true;

  @override
  Future<List<String>> listDesktopNavigationWindows() async => [
    'native-123-456',
  ];

  DesktopNavigationReceipt receipt(
    DesktopNavigationTarget target,
    String status,
  ) => DesktopNavigationReceipt.parse({
    'requestId': '01234567-89ab-4def-8123-456789abcdef',
    'workspaceId': target.workspaceId,
    'relativePath': target.relativePath,
    'windowId': target.windowId,
    'action': target.action.wire,
    'status': status,
    'applied': status == 'applied',
    'errorCode': null,
  }, target);

  @override
  Future<DesktopNavigationReceipt> requestDesktopNavigation({
    required String workspaceId,
    required MobileWorkspaceDirectoryEntry entry,
    required String windowId,
    required DesktopNavigationAction action,
    required bool includeHidden,
  }) async {
    expect(includeHidden, isFalse);
    final target = DesktopNavigationTarget(
      workspaceId: workspaceId,
      relativePath: entry.relativePath,
      windowId: windowId,
      action: action,
    );
    navigations.add(target);
    return receipt(target, 'accepted');
  }

  @override
  Future<DesktopNavigationReceipt> pollDesktopNavigation(
    DesktopNavigationReceipt request,
  ) async {
    polls++;
    return receipt(request.target, 'applied');
  }
}

class _NestedGitClient extends _DetailsClient {
  final scopes = <String>[];
  final patches = <(String, String, MobileGitDiffArea)>[];
  bool unavailable = false;
  @override
  bool get supportsNestedGitScope => true;
  @override
  bool get supportsNestedGitWrites => false;
  @override
  Future<MobileNestedGitScope> loadNestedGitScope(
    String workspaceId,
    String gitRoot,
  ) async {
    expect(workspaceId, 'workspace');
    scopes.add(gitRoot);
    if (unavailable) throw StateError('Repository no longer available');
    return MobileNestedGitScope.parse(
      {
        'workspaceId': workspaceId,
        'gitRoot': gitRoot,
        'branch': 'inner-main',
        'detachedHead': false,
        'checkoutSupported': false,
        'truncated': false,
        'items': [
          {
            'relativePath': 'note.txt',
            'status': 'modified',
            'staged': true,
            'unstaged': false,
            'untracked': false,
          },
        ],
      },
      workspaceId,
      gitRoot,
    );
  }

  @override
  Future<MobileWorkspaceFileDiff> loadNestedGitPatch(
    MobileNestedGitScope scope,
    String path,
    MobileGitDiffArea area,
  ) async {
    patches.add((scope.gitRoot, path, area));
    return parseNestedGitPatch(
      {
        'workspaceId': scope.workspaceId,
        'gitRoot': scope.gitRoot,
        'relativePath': path,
        'area': area.name,
        'fullContext': false,
        'truncated': false,
        'patch': '@@ -1 +1 @@\n-old\n+inner\n',
      },
      scope,
      path,
      area,
    );
  }
}

class _FilenameCursorClient extends _Client {
  final filenameCalls = <String>[];
  bool refreshSupported = true;
  static const _session = '12345678-1234-1234-1234-123456789abc';
  @override
  bool get supportsWorkspaceFilenameCursor => true;
  @override
  bool get supportsWorkspaceFilenameRefresh => refreshSupported;

  MobileWorkspaceFilenameCursorPage _filenamePage(int page, String query) =>
      MobileWorkspaceFilenameCursorPage(
        sessionId: _session,
        workspaceId: 'workspace',
        query: query,
        showHidden: false,
        page: page,
        hasMore: page == 0,
        scannedDirectories: page + 1,
        scannedEntries: (page + 1) * 10,
        items: [_entry(page == 0 ? 'src/needle.txt' : 'other/needle2.txt')],
      );

  @override
  Future<MobileWorkspaceFilenameCursorPage> startWorkspaceFilenameCursor({
    required String workspaceId,
    required String query,
    required bool showHidden,
    bool fresh = false,
  }) async {
    expect(workspaceId, 'workspace');
    expect(showHidden, false);
    filenameCalls.add(fresh ? 'fresh:$query' : 'start:$query');
    return _filenamePage(0, query);
  }

  @override
  Future<MobileWorkspaceFilenameCursorPage> nextWorkspaceFilenameCursor(
    MobileWorkspaceFilenameCursorPage previous,
  ) async {
    filenameCalls.add('next:${previous.page + 1}');
    return _filenamePage(previous.page + 1, previous.query);
  }

  @override
  Future<void> cancelWorkspaceFilenameCursor(String sessionId) async {
    filenameCalls.add('cancel:$sessionId');
  }
}

class _Connection extends HostConnectionController {
  _Connection(this.client);
  final _Client client;
  @override
  Future<MobileRuntimeClient> build(String hostId) async => client;
}

class _LiveBrowseClient extends _Client {
  final changes = StreamController<MobileRuntimeEvent>.broadcast();
  @override
  Stream<MobileRuntimeEvent> get events => changes.stream;

  void changed(String workspace) => changes.add(
    MobileRuntimeEvent('workspaceFilesChanged', {'workspaceId': workspace}),
  );

  @override
  Future<MobileWorkspaceDirectoryPage> listWorkspaceDirectory({
    required String workspaceId,
    String relativePath = '',
    int offset = 0,
    int limit = 100,
    bool showHidden = false,
    MobileWorkspaceDirectoryView? view,
  }) async {
    folderReads.add((relativePath, offset, showHidden));
    if (delayRoot) {
      return (pendingRoot = Completer<MobileWorkspaceDirectoryPage>()).future;
    }
    return _page(entries.toList());
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  testWidgets('scoped Host events refresh Explorer without hiding stale rows', (
    tester,
  ) async {
    final client = _LiveBrowseClient();
    client.entries
      ..clear()
      ..add(_entry('old-needle.txt'));
    addTearDown(client.changes.close);
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          hostConnectionControllerProvider.overrideWith2(
            (_) => _Connection(client),
          ),
        ],
        child: const MaterialApp(
          home: WorkspaceDirectoryBrowserScreen(
            hostId: 'host',
            workspaceId: 'workspace',
            workspaceName: 'Workspace',
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(client.folderReads, [('', 0, false)]);
    client.changed('another');
    await tester.pump(const Duration(seconds: 1));
    expect(client.folderReads.length, 1);
    client.delayRoot = true;
    for (var i = 0; i < 1000; i++) {
      client.changed('workspace');
    }
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 120));
    await tester.pump();
    expect(client.folderReads.length, 2);
    final old = find.byKey(const ValueKey('old-needle.txt'));
    expect(old, findsOneWidget);
    expect(tester.widget<ListTile>(old).onTap, isNull);
    client.entries
      ..clear()
      ..add(_entry('new-needle.txt'));
    client.pendingRoot!.complete(_page(client.entries));
    client.delayRoot = false;
    await tester.pumpAndSettle();
    expect(old, findsNothing);
    final next = find.byKey(const ValueKey('new-needle.txt'));
    expect(next, findsOneWidget);
    expect(tester.widget<ListTile>(next).onTap, isNotNull);
    await tester.enterText(
      find.byKey(const ValueKey('directory-inline-name-filter')),
      'needle',
    );
    await tester.pump(const Duration(milliseconds: 200));
    await tester.pumpAndSettle();
    final before = client.folderReads.length;
    client.delayRoot = true;
    client.changed('workspace');
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 120));
    await tester.pump();
    expect(client.folderReads.length, before + 1);
    expect(next, findsOneWidget);
    expect(tester.widget<ListTile>(next).onTap, isNull);
    client.entries
      ..clear()
      ..add(_entry('latest-needle.txt'));
    client.pendingRoot!.complete(_page(client.entries));
    client.delayRoot = false;
    await tester.pumpAndSettle();
    expect(next, findsNothing);
    expect(find.byKey(const ValueKey('latest-needle.txt')), findsOneWidget);
    await tester.pumpWidget(const SizedBox.shrink());
    client.changed('workspace');
    await tester.pump(const Duration(seconds: 1));
    expect(client.folderReads.length, before + 1);
  });
  testWidgets(
    'Explorer uses only the selected nested folder root and never downloads or falls back',
    (tester) async {
      final client = _NestedGitClient();
      tester.view.physicalSize = const Size(320, 740);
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
            home: WorkspaceDirectoryBrowserScreen(
              hostId: 'host',
              workspaceId: 'workspace',
              workspaceName: 'Workspace',
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Actions for src'));
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text('Use as Source Control Root'));
      await tester.tap(find.text('Use as Source Control Root'));
      await tester.pumpAndSettle();
      expect(client.scopes, ['src']);
      expect(find.text('/src'), findsOneWidget);
      expect(find.text('inner-main'), findsOneWidget);
      await tester.tap(
        find.byKey(const ValueKey('nested-git-staged-note.txt')),
      );
      await tester.pumpAndSettle();
      expect(client.patches, [('src', 'note.txt', MobileGitDiffArea.staged)]);
      expect(find.text('/src · Staged'), findsOneWidget);
      await tester.pageBack();
      await tester.pumpAndSettle();
      await tester.pageBack();
      await tester.pumpAndSettle();
      expect(client.fileReads, isEmpty);
      expect(client.folderReads, [('', 0, false)]);
      await tester.tap(find.byTooltip('Folder places'));
      await tester.pumpAndSettle();
      expect(find.text('Last nested repository'), findsOneWidget);
      await tester.tap(
        find.byKey(const ValueKey('directory-place-nested-git')),
      );
      await tester.pumpAndSettle();
      expect(client.scopes, ['src', 'src']);
      expect(find.text('inner-main'), findsOneWidget);
      await tester.pageBack();
      await tester.pumpAndSettle();
      client.unavailable = true;
      await tester.tap(find.byTooltip('Folder places'));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('directory-place-nested-git')),
      );
      await tester.pumpAndSettle();
      expect(client.scopes, ['src', 'src', 'src']);
      expect(
        find.textContaining(
          'Cannot inspect this folder as an independent Git repository',
        ),
        findsOneWidget,
      );
      expect(find.text('inner-main'), findsNothing);
      await tester.pageBack();
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Folder places'));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Forget last nested repository'));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('directory-place-nested-git')),
        findsNothing,
      );
      expect(client.fileReads, isEmpty);
      expect(client.folderReads, [('', 0, false)]);
      expect(tester.takeException(), isNull);
    },
  );
  testWidgets(
    'Explorer desktop navigation sends only the explicitly selected file and no file bytes',
    (tester) async {
      final client = _DesktopClient();
      tester.view.physicalSize = const Size(320, 740);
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
            home: WorkspaceDirectoryBrowserScreen(
              hostId: 'host',
              workspaceId: 'workspace',
              workspaceName: 'Workspace',
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Actions for note.txt'));
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text('Open / reveal on desktop'));
      await tester.tap(find.text('Open / reveal on desktop'));
      await tester.pumpAndSettle();
      expect(client.navigations, isEmpty);
      expect(find.text('GPUI · native-123-456'), findsOneWidget);
      await tester.tap(find.text('Send to desktop'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 550));
      await tester.pumpAndSettle();
      expect(find.text('Desktop confirmed the file is open.'), findsOneWidget);
      expect(client.navigations.single.workspaceId, 'workspace');
      expect(client.navigations.single.relativePath, 'note.txt');
      expect(client.navigations.single.action, DesktopNavigationAction.open);
      expect(client.polls, 1);
      expect(client.fileReads, isEmpty);
      await tester.tap(find.text('Done'));
      await tester.pumpAndSettle();
      expect(find.text('note.txt'), findsOneWidget);
      expect(client.folderReads, [('', 0, false)]);
      expect(tester.takeException(), isNull);
    },
  );
  testWidgets(
    'Explorer full path and folder details use metadata only and copy the native Host path',
    (tester) async {
      final client = _DetailsClient();
      final copied = <String>[];
      final messenger =
          TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
        if (call.method == 'Clipboard.setData') {
          copied.add((call.arguments as Map)['text'] as String);
        }
        return null;
      });
      addTearDown(
        () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
      );
      tester.view.physicalSize = const Size(320, 740);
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
            builder: (context, child) => MediaQuery(
              data: MediaQuery.of(context)
                  .copyWith(textScaler: TextScaler.linear(1.25)),
              child: child!,
            ),
            home: const WorkspaceDirectoryBrowserScreen(
              hostId: 'host',
              workspaceId: 'workspace',
              workspaceName: 'Workspace',
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(client.inspections, isEmpty);
      await tester.tap(find.byTooltip('Actions for note.txt'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Copy full Host path'));
      await tester.pumpAndSettle();
      expect(copied, [r'D:\Workspace\repo\note.txt']);
      expect(client.inspections, [('note.txt', false, false)]);
      await tester.tap(find.byTooltip('Actions for src'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Folder details'));
      await tester.pumpAndSettle();
      expect(client.inspections.length, 1);
      final calculate = find.byKey(
        const ValueKey('file-details-host-metadata'),
      );
      await tester.ensureVisible(calculate);
      await tester.tap(calculate);
      await tester.pumpAndSettle();
      expect(find.text('4.0 KiB (4096 bytes)'), findsOneWidget);
      expect(client.inspections.last, ('src', false, true));
      final copy = find.byKey(const ValueKey('file-details-copy-full-path'));
      await tester.ensureVisible(copy);
      await tester.pumpAndSettle();
      await tester.tap(copy);
      await tester.pumpAndSettle();
      expect(copied, [r'D:\Workspace\repo\note.txt', r'D:\Workspace\repo\src']);
      expect(client.inspections.last, ('src', false, false));
      expect(client.folderReads, [('', 0, false)]);
      expect(client.fileReads, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'disposing Explorer while resolving a full path never changes the clipboard',
    (tester) async {
      final client = _DetailsClient()
        ..pendingDetails = Completer<WorkspaceEntryDetails>();
      final copied = <String>[];
      final messenger =
          TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
        if (call.method == 'Clipboard.setData') {
          copied.add((call.arguments as Map)['text'] as String);
        }
        return null;
      });
      addTearDown(
        () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
      );
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            hostConnectionControllerProvider.overrideWith2(
              (_) => _Connection(client),
            ),
          ],
          child: const MaterialApp(
            home: WorkspaceDirectoryBrowserScreen(
              hostId: 'host',
              workspaceId: 'workspace',
              workspaceName: 'Workspace',
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Actions for note.txt'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Copy full Host path'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      expect(client.inspections.length, 1);
      await tester.pumpWidget(const SizedBox.shrink());
      final file = client.entries.last;
      client.pendingDetails!.complete(
        details_sample.parse(file, details_sample.detailJson(file)),
      );
      await tester.pumpAndSettle();
      expect(copied, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );
  testWidgets(
    'Explorer multi-selection creates Host ZIP and refreshes without downloading',
    (tester) async {
      final client = _ZipClient();
      tester.view.physicalSize = const Size(320, 740);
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
            builder: (context, child) => MediaQuery(
              data: MediaQuery.of(context)
                  .copyWith(textScaler: TextScaler.linear(1.25)),
              child: child!,
            ),
            home: const WorkspaceDirectoryBrowserScreen(
              hostId: 'host',
              workspaceId: 'workspace',
              workspaceName: 'Workspace',
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Actions for src'));
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text('Select items'));
      await tester.tap(find.text('Select items'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('note.txt'));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('directory-batch-zip')));
      await tester.pumpAndSettle();
      if (find.text('Review ZIP').evaluate().isEmpty) {
        await tester.tap(find.text('Create ZIP on Host'));
        await tester.pumpAndSettle();
      }
      expect(find.text('Review ZIP'), findsOneWidget);
      expect(client.archives, isEmpty);
      await tester.tap(find.text('Review ZIP'));
      await tester.pumpAndSettle();
      expect(client.reviewedRoots.toSet(), {'src', 'note.txt'});
      expect(client.archives, isEmpty);
      await tester.tap(find.text('Create ZIP'));
      await tester.pumpAndSettle();
      expect(client.archives, ['workspace-selection.zip']);
      expect(client.fileReads, isEmpty);
      await tester.tap(find.text('Done'));
      await tester.pumpAndSettle();
      expect(find.text('workspace-selection.zip'), findsOneWidget);
      expect(client.folderReads, [('', 0, false), ('', 0, false)]);
      expect(tester.takeException(), isNull);
    },
  );
  test(
    'browse cache is bounded, isolated by source and contains no edit SHA',
    () {
      final cache = MobileWorkspaceBrowseCache();
      final source = Object(), other = Object();
      const scope = ('host', 'workspace', 'dir', false);
      cache.recordDirectory(scope, source, [_entry('dir/a')], 650);
      expect(cache.directory(scope, other), isNull);
      expect(
        cache.directory(('host', 'workspace', 'dir', true), source),
        isNull,
      );
      expect(cache.directory(scope, source)?.offset, 650);
      cache.saveOffset(scope, source, 820);
      expect(cache.directory(scope, source)?.offset, 820);
      for (var i = 0; i < 20; i++) {
        cache.recordDirectory(
          ('host', 'workspace', '$i', false),
          source,
          [_entry('a')],
          0,
        );
      }
      expect(cache.directoryCount, MobileWorkspaceBrowseCache.maxDirectories);
      expect(cache.directory(scope, source), isNull);
      const file = ('host', 'workspace', 'a');
      cache.recordText(
        file,
        source,
        const MobileWorkspaceTextPreview(
          relativePath: 'a',
          text: 'text',
          isText: true,
          totalBytes: 4,
          truncated: false,
          mimeType: 'text/plain',
          originalSha256: 'verified',
        ),
      );
      expect(cache.text(file, source)?.text, 'text');
      expect(cache.text(file, source)?.originalSha256, isNull);
      expect(cache.text(file, other), isNull);
      cache.invalidateWorkspace('host', 'workspace');
      expect(cache.textCount, 0);
      expect(cache.directoryCount, 0);
    },
  );

  test('image preview downloads the first 256 KiB only once', () async {
    final bytes = Uint8List(768 * 1024);
    bytes.setAll(0, [137, 80, 78, 71, 13, 10, 26, 10]);
    final offsets = <int>[];
    var received = 0;
    final reader = MobileWorkspacePreviewReader((offset, length) async {
      offsets.add(offset);
      final end = (offset + length).clamp(0, bytes.length);
      final chunk = Uint8List.sublistView(bytes, offset, end);
      received += chunk.length;
      return MobileWorkspaceFileRange(
        relativePath: 'img.png',
        offset: offset,
        nextOffset: end,
        totalBytes: bytes.length,
        mimeType: 'image/png',
        isText: false,
        bytes: chunk,
      );
    }, isCancelled: () => false);
    expect((await reader.readText()).isText, isFalse);
    final image = await reader.readImage();
    expect(image.bytes, bytes);
    expect(offsets, [0, 256 * 1024, 512 * 1024]);
    expect(received, bytes.length);
  });

  test('a cancelled preview does not request further file ranges', () async {
    var cancelled = false;
    var reads = 0;
    final first = Completer<MobileWorkspaceFileRange>();
    final reader = MobileWorkspacePreviewReader((offset, length) {
      reads++;
      return first.future;
    }, isCancelled: () => cancelled);
    final loading = reader.readText();
    final check = expectLater(loading, throwsStateError);
    cancelled = true;
    first.complete(
      MobileWorkspaceFileRange(
        relativePath: 'large.txt',
        offset: 0,
        nextOffset: 10,
        totalBytes: 1000000,
        mimeType: 'text/plain',
        isText: true,
        bytes: List.filled(10, 65),
      ),
    );
    await check;
    expect(reads, 1);
  });

  testWidgets(
    'folder back restores scroll, cached rows are read-only and pure viewing avoids reload',
    (tester) async {
      final client = _Client();
      tester.view.physicalSize = const Size(390, 844);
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
            home: WorkspaceDirectoryBrowserScreen(
              hostId: 'host',
              workspaceId: 'workspace',
              workspaceName: 'Workspace',
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(client.folderReads, [('', 0, false)]);
      final list = find.byType(ListView);
      final scroll = tester.widget<ListView>(list).controller!;
      scroll.jumpTo(650);
      await tester.pumpAndSettle();
      expect(find.text('src'), findsOneWidget);
      await tester.tap(find.text('src'));
      await tester.pumpAndSettle();
      expect(client.folderReads.last, ('src', 0, false));
      expect(find.text('readme.txt'), findsOneWidget);
      await tester.tap(find.text('readme.txt'));
      await tester.pumpAndSettle();
      expect(find.text('original file contents'), findsOneWidget);
      await tester.pageBack();
      await tester.pumpAndSettle();
      expect(client.folderReads.length, 2);
      client.delayRoot = true;
      await tester.tap(find.byTooltip('Parent folder'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
      expect(client.folderReads.length, 3);
      expect(
        find.byKey(const ValueKey('mobile-folder-cache-verifying')),
        findsOneWidget,
      );
      expect(scroll.offset, closeTo(650, 1));
      final tile = tester.widget<ListTile>(
        find.ancestor(of: find.text('src'), matching: find.byType(ListTile)),
      );
      expect(tile.onTap, isNull);
      client.pendingRoot!.complete(_page(client.entries, more: true));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('mobile-folder-cache-verifying')),
        findsNothing,
      );
      expect(scroll.offset, closeTo(650, 1));
      final verified = tester.widget<ListTile>(
        find.ancestor(of: find.text('src'), matching: find.byType(ListTile)),
      );
      expect(verified.onTap, isNotNull);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'reopening text displays read-only cache until latest file arrives',
    (tester) async {
      final client = _Client();
      final container = ProviderContainer(
        overrides: [
          hostConnectionControllerProvider.overrideWith2(
            (_) => _Connection(client),
          ),
        ],
      );
      addTearDown(container.dispose);
      final sub = container.listen(
        hostConnectionControllerProvider('host'),
        (_, _) {},
      );
      addTearDown(sub.close);
      await tester.pumpWidget(
        UncontrolledProviderScope(
          container: container,
          child: MaterialApp(
            home: Builder(
              builder: (context) => Scaffold(
                body: TextButton(
                  onPressed: () => Navigator.of(context).push<void>(
                    MaterialPageRoute<void>(
                      builder: (_) => const WorkspaceFileViewerScreen(
                        hostId: 'host',
                        workspaceId: 'workspace',
                        relativePath: 'a.txt',
                      ),
                    ),
                  ),
                  child: const Text('Open'),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Open'));
      await tester.pumpAndSettle();
      expect(find.byTooltip('Edit text'), findsOneWidget);
      await tester.pageBack();
      await tester.pumpAndSettle();
      client.delayFile = true;
      client.body = 'new host contents';
      await tester.tap(find.text('Open'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 350));
      expect(
        find.byKey(const ValueKey('mobile-file-cache-verifying')),
        findsOneWidget,
      );
      expect(find.text('original file contents'), findsOneWidget);
      expect(find.byTooltip('Edit text'), findsNothing);
      expect(client.fileReads.length, 2);
      client.pendingFile!.complete(client.range('a.txt'));
      await tester.pumpAndSettle();
      expect(find.text('new host contents'), findsOneWidget);
      expect(find.byTooltip('Edit text'), findsOneWidget);
      expect(
        find.byKey(const ValueKey('mobile-file-cache-verifying')),
        findsNothing,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'warm filename hints are immediate and read-only until the Host verifies them',
    (tester) async {
      final client = _Client();
      tester.view.physicalSize = const Size(390, 844);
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
            home: WorkspaceDirectoryBrowserScreen(
              hostId: 'host',
              workspaceId: 'workspace',
              workspaceName: 'Workspace',
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final filter = find.byKey(const ValueKey('directory-inline-name-filter'));
      final result = find.byKey(const ValueKey('src/readme.txt'));
      await tester.enterText(filter, 'readme');
      await tester.pump(const Duration(milliseconds: 200));
      await tester.pumpAndSettle();
      expect(result, findsOneWidget);
      expect(tester.widget<ListTile>(result).onLongPress, isNotNull);

      final before = client.folderReads.length;
      final gate = Completer<void>();
      client.gatedDirectory = 'src';
      client.directoryGate = gate;
      await tester.enterText(filter, 'readm');
      await tester.pump();
      expect(result, findsOneWidget);
      expect(tester.widget<ListTile>(result).onLongPress, isNull);
      expect(tester.widget<ListTile>(result).onTap, isNull);
      expect(client.folderReads.length, before);
      await tester.pump(const Duration(milliseconds: 200));
      await tester.pump();
      expect(client.folderReads.skip(before), [('src', 0, false)]);
      expect(result, findsOneWidget);
      expect(tester.widget<ListTile>(result).onLongPress, isNull);
      gate.complete();
      await tester.pumpAndSettle();
      expect(tester.widget<ListTile>(result).onLongPress, isNotNull);
      await tester.longPress(result);
      await tester.pumpAndSettle();
      expect(find.text('Copy relative path'), findsOneWidget);
      expect(client.fileReads, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'capable Host uses filename cursor pages without directory scans',
    (tester) async {
      final client = _FilenameCursorClient();
      tester.view.physicalSize = const Size(390, 844);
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
            home: WorkspaceDirectoryBrowserScreen(
              hostId: 'host',
              workspaceId: 'workspace',
              workspaceName: 'Workspace',
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final before = client.folderReads.length;
      await tester.enterText(
        find.byKey(const ValueKey('directory-inline-name-filter')),
        'needle',
      );
      await tester.pump(const Duration(milliseconds: 200));
      await tester.pumpAndSettle();
      expect(client.filenameCalls, ['start:needle', 'next:1']);
      expect(client.folderReads.length, before);
      await tester
          .widget<RefreshIndicator>(find.byType(RefreshIndicator))
          .onRefresh();
      await tester.pumpAndSettle();
      expect(client.filenameCalls, [
        'start:needle',
        'next:1',
        'fresh:needle',
        'next:1',
      ]);
      expect(client.folderReads.length, before);
      final first = find.byKey(const ValueKey('src/needle.txt'));
      expect(first, findsOneWidget);
      expect(find.byKey(const ValueKey('other/needle2.txt')), findsOneWidget);
      expect(tester.widget<ListTile>(first).onLongPress, isNotNull);
      await tester.longPress(first);
      await tester.pumpAndSettle();
      expect(find.text('Copy relative path'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'refresh falls back to uncached folder traversal on an older cursor Host',
    (tester) async {
      final client = _FilenameCursorClient()..refreshSupported = false;
      tester.view.physicalSize = const Size(390, 844);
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
            home: WorkspaceDirectoryBrowserScreen(
              hostId: 'host',
              workspaceId: 'workspace',
              workspaceName: 'Workspace',
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const ValueKey('directory-inline-name-filter')),
        'needle',
      );
      await tester.pump(const Duration(milliseconds: 200));
      await tester.pumpAndSettle();
      expect(client.filenameCalls, ['start:needle', 'next:1']);
      final before = client.folderReads.length;
      await tester
          .widget<RefreshIndicator>(find.byType(RefreshIndicator))
          .onRefresh();
      await tester.pumpAndSettle();
      expect(client.filenameCalls, ['start:needle', 'next:1']);
      expect(client.folderReads.length, greaterThan(before));
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('folder breadcrumbs jump directly to root on a narrow phone', (
    tester,
  ) async {
    final client = _Client();
    tester.view.physicalSize = const Size(320, 640);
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
          home: WorkspaceDirectoryBrowserScreen(
            hostId: 'host',
            workspaceId: 'workspace',
            workspaceName: 'Workspace',
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final scroll = tester.widget<ListView>(find.byType(ListView)).controller!;
    scroll.jumpTo(650);
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey<String>('src')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey<String>('src/deep')));
    await tester.pumpAndSettle();
    expect(find.text('nested.txt'), findsOneWidget);
    expect(
      find.byKey(const ValueKey('mobile-folder-ancestor-src')),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey('mobile-folder-ancestor-')),
      findsOneWidget,
    );
    await tester.tap(find.byKey(const ValueKey('mobile-folder-ancestor-')));
    await tester.pumpAndSettle();
    expect(client.folderReads.map((r) => r.$1), ['', 'src', 'src/deep', '']);
    expect(scroll.offset, closeTo(650, 1));
    expect(
      find.byKey(const ValueKey('directory-inline-name-filter')),
      findsOneWidget,
    );
    expect(find.byTooltip('Quick Open File'), findsNothing);
    expect(find.byTooltip('Folder actions'), findsOneWidget);
    await tester.tap(find.byTooltip('Folder actions'));
    await tester.pumpAndSettle();
    expect(find.text('Refresh Folder'), findsOneWidget);
    expect(find.text('Show hidden files'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'near-bottom scroll loads one next page and stops on error until retry',
    (tester) async {
      final client = _Client()..delayNext = true;
      tester.view.physicalSize = const Size(390, 844);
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
            home: WorkspaceDirectoryBrowserScreen(
              hostId: 'host',
              workspaceId: 'workspace',
              workspaceName: 'Workspace',
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final scroll = tester.widget<ListView>(find.byType(ListView)).controller!;
      expect(client.folderReads, [('', 0, false)]);
      scroll.jumpTo(scroll.position.maxScrollExtent);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 150));
      expect(client.folderReads, [('', 0, false), ('', 100, false)]);
      scroll.jumpTo(scroll.position.maxScrollExtent - 5);
      scroll.jumpTo(scroll.position.maxScrollExtent);
      await tester.pump(const Duration(milliseconds: 150));
      expect(client.folderReads.length, 2);
      client.delayNext = false;
      client.pendingNext!.completeError(StateError('Next page failed'));
      await tester.pumpAndSettle();
      scroll.jumpTo(scroll.position.maxScrollExtent - 5);
      scroll.jumpTo(scroll.position.maxScrollExtent);
      await tester.pumpAndSettle();
      expect(client.folderReads.length, 2);
      expect(find.textContaining('Next page failed'), findsOneWidget);
      await tester.tap(find.textContaining('Next page failed'));
      await tester.pumpAndSettle();
      // Retry only the failed page, preserving the verified first page.
      expect(client.folderReads.length, 3);
      expect(client.folderReads.last, ('', 100, false));
      scroll.jumpTo(scroll.position.maxScrollExtent);
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey<String>('file-129.txt')),
        findsOneWidget,
      );
      expect(client.folderReads.length, 3);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'create folder validates name, preserves conflict draft and refreshes parent',
    (tester) async {
      final client = _Client()..createEnabled = true;
      tester.view.physicalSize = const Size(320, 640);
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
            home: WorkspaceDirectoryBrowserScreen(
              hostId: 'host',
              workspaceId: 'workspace',
              workspaceName: 'Workspace',
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Folder actions'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('New folder'));
      await tester.pumpAndSettle();
      final field = find.byType(TextFormField);
      final button = find.widgetWithText(FilledButton, 'Create folder');
      await tester.enterText(field, '../escape');
      await tester.pumpAndSettle();
      expect(tester.widget<FilledButton>(button).onPressed, isNull);
      expect(client.createdFolders, isEmpty);
      await tester.enterText(field, 'existing');
      await tester.pumpAndSettle();
      await tester.tap(button);
      await tester.pumpAndSettle();
      expect(find.textContaining('A folder already exists'), findsOneWidget);
      expect(find.text('existing'), findsOneWidget);
      expect(client.createdFolders, isEmpty);
      await tester.enterText(field, '新資料夾');
      await tester.pumpAndSettle();
      await tester.tap(button);
      await tester.pumpAndSettle();
      expect(client.createdFolders, ['新資料夾']);
      expect(find.byKey(const ValueKey<String>('新資料夾')), findsOneWidget);
      expect(client.folderReads, [('', 0, false), ('', 0, false)]);
      expect(tester.takeException(), isNull);
    },
  );
}
