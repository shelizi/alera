import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_search_history.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_content_search_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

const _id = '12345678-1234-1234-1234-123456789abc';
const _session = MobileWorkspaceContentCursorSession(
  id: _id,
  workspaceId: 'ws',
);

MobileWorkspaceContentHit _hit(int line) => MobileWorkspaceContentHit(
  relativePath: 'src/main.rs',
  line: line,
  column: 1,
  matched: 'needle',
  before: '',
  after: '',
  textSha256: 'a' * 64,
);

MobileWorkspaceContentCursorPage _page(
  List<int> lines,
  int total, {
  bool done = false,
  int scanned = 1,
  int? readBytes,
  int? indexSkippedFiles,
}) => MobileWorkspaceContentCursorPage(
  result: MobileWorkspaceContentSearchResult(
    items: lines.map(_hit).toList(),
    scannedFiles: scanned,
    skippedFiles: 0,
    limited: false,
    readBytes: readBytes,
    indexSkippedFiles: indexSkippedFiles,
  ),
  totalMatches: total,
  done: done,
);

class _FakeCursor implements MobileWorkspaceContentCursorClient {
  final starts = <(String, String, bool)>[];
  final requests = <int>[];
  final responses = <Completer<MobileWorkspaceContentCursorPage>>[];
  final cancelled = <String>[];
  Completer<MobileWorkspaceContentCursorSession>? pendingStart;

  @override
  bool get supportsWorkspaceContentCursor => true;

  @override
  Future<MobileWorkspaceContentCursorSession> startWorkspaceContentCursor({
    required String workspaceId,
    required String query,
    bool caseSensitive = false,
  }) async {
    starts.add((workspaceId, query, caseSensitive));
    return pendingStart?.future ?? _session;
  }

  @override
  Future<MobileWorkspaceContentCursorPage> nextWorkspaceContentCursor(
    MobileWorkspaceContentCursorSession session,
    int page,
  ) {
    expect(session, same(_session));
    requests.add(page);
    final response = Completer<MobileWorkspaceContentCursorPage>();
    responses.add(response);
    return response.future;
  }

  @override
  Future<void> cancelWorkspaceContentCursor(
    MobileWorkspaceContentCursorSession session,
  ) async {
    cancelled.add(session.id);
  }
}

Future<void> _open(WidgetTester tester, _FakeCursor client) async {
  await tester.pumpWidget(
    MaterialApp(
      home: WorkspaceContentSearchScreen(
        workspaceId: 'ws',
        cursorClient: client,
        search: (_, _) async => throw StateError('Legacy search must not run'),
        openHit: (_) async {},
        quickOpen: () async {},
      ),
    ),
  );
  await tester.enterText(find.byType(TextField), 'needle');
  await tester.pump();
  await tester.tap(find.byTooltip('Search workspace'));
  await tester.pump();
}

class _AdvancedFakeCursor extends _FakeCursor
    implements MobileWorkspaceContentOptionsClient {
  final advancedStarts =
      <(String, String, bool, MobileWorkspaceContentSearchOptions)>[];

  @override
  bool get supportsWorkspaceContentOptions => true;

  @override
  Future<MobileWorkspaceContentCursorSession> startWorkspaceContentWithOptions({
    required String workspaceId,
    required String query,
    required MobileWorkspaceContentSearchOptions options,
    bool caseSensitive = false,
  }) async {
    advancedStarts.add((workspaceId, query, caseSensitive, options));
    return _session;
  }
}

class _MemorySearchHistory implements MobileWorkspaceSearchHistoryRepository {
  _MemorySearchHistory(this.state);

  MobileWorkspaceSearchHistory state;
  int updates = 0;

  @override
  Future<MobileWorkspaceSearchHistory> load() async => state;

  @override
  Future<MobileWorkspaceSearchHistory> update(
    MobileWorkspaceSearchHistory Function(MobileWorkspaceSearchHistory) change,
  ) async {
    updates++;
    return state = change(state);
  }
}

void main() {
  testWidgets('saved recipe restores exact options without submitting search', (
    tester,
  ) async {
    final client = _AdvancedFakeCursor();
    const saved = MobileWorkspaceSearchRecipe(
      query: r'token\d+',
      caseSensitive: true,
      options: MobileWorkspaceContentSearchOptions(
        regex: true,
        wholeWord: true,
        include: '*.rs',
        exclude: 'generated/**',
      ),
    );
    final history = _MemorySearchHistory(
      MobileWorkspaceSearchHistory(favorites: [saved]),
    );
    await tester.pumpWidget(
      MaterialApp(
        home: WorkspaceContentSearchScreen(
          workspaceId: 'ws',
          cursorClient: client,
          historyRepository: history,
          search: (_, _) async => throw StateError('legacy search'),
          openHit: (_) async {},
          quickOpen: () async {},
        ),
      ),
    );
    await tester.tap(find.byTooltip('Search history'));
    await tester.pumpAndSettle();
    expect(find.text('Favorites'), findsOneWidget);
    await tester.tap(find.text(saved.query));
    await tester.pumpAndSettle();
    expect(client.requests, isEmpty);
    expect(client.advancedStarts, isEmpty);
    expect(history.updates, 0);
    expect(
      tester
          .widget<TextField>(
            find.byKey(const ValueKey('workspace-search-include')),
          )
          .controller!
          .text,
      '*.rs',
    );
    expect(
      tester
          .widget<TextField>(
            find.byKey(const ValueKey('workspace-search-exclude')),
          )
          .controller!
          .text,
      'generated/**',
    );
    await tester.tap(find.byTooltip('Search workspace'));
    await tester.pump();
    expect(client.advancedStarts.single.$2, saved.query);
    expect(client.advancedStarts.single.$3, true);
    expect(client.advancedStarts.single.$4.toJson(), saved.options.toJson());
    expect(history.state.recent.single.sameAs(saved), isTrue);
    client.responses[0].complete(_page([], 0, done: true));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Search history'));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Manage search history'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Clear recent searches'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Clear'));
    await tester.pumpAndSettle();
    expect(history.state.recent, isEmpty);
    expect(history.state.favorites.single.sameAs(saved), isTrue);
    expect(find.text('No recent searches'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'older host does not silently downgrade saved advanced searches',
    (tester) async {
      final client = _FakeCursor();
      const saved = MobileWorkspaceSearchRecipe(
        query: 'needle',
        caseSensitive: true,
        options: MobileWorkspaceContentSearchOptions(regex: true),
      );
      final history = _MemorySearchHistory(
        MobileWorkspaceSearchHistory(favorites: [saved]),
      );
      await tester.pumpWidget(
        MaterialApp(
          home: WorkspaceContentSearchScreen(
            workspaceId: 'ws',
            cursorClient: client,
            historyRepository: history,
            search: (_, _) async => throw StateError('legacy search'),
            openHit: (_) async {},
            quickOpen: () async {},
          ),
        ),
      );
      await tester.tap(find.byTooltip('Search history'));
      await tester.pumpAndSettle();
      expect(find.textContaining('Requires an updated host'), findsOneWidget);
      await tester.tap(find.text('needle'));
      await tester.pumpAndSettle();
      expect(find.text('Favorites'), findsOneWidget);
      expect(client.starts, isEmpty);
      expect(history.updates, 0);
      await tester.tap(find.byTooltip('Remove favorite'));
      await tester.pumpAndSettle();
      expect(history.state.favorites, isEmpty);
      expect(find.text('No favorites'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );
  testWidgets('advanced search sends regex, whole-word and glob options', (
    tester,
  ) async {
    final client = _AdvancedFakeCursor();
    await tester.pumpWidget(
      MaterialApp(
        home: WorkspaceContentSearchScreen(
          workspaceId: 'ws',
          cursorClient: client,
          search: (_, _) async => throw StateError('legacy path'),
          openHit: (_) async {},
          quickOpen: () async {},
        ),
      ),
    );
    await tester.enterText(find.byType(TextField), r'token\d+');
    await tester.tap(find.text('Regex (.*)'));
    await tester.pump();
    await tester.tap(find.text('Whole word'));
    await tester.pump();
    await tester.tap(find.text('Path filters'));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('workspace-search-include')),
      '*.rs',
    );
    await tester.enterText(
      find.byKey(const ValueKey('workspace-search-exclude')),
      'generated/**',
    );
    await tester.pump();
    await tester.tap(find.byTooltip('Search workspace'));
    await tester.pump();
    expect(client.starts, isEmpty);
    final (workspace, query, matchCase, options) = client.advancedStarts.single;
    expect(workspace, 'ws');
    expect(query, r'token\d+');
    expect(matchCase, false);
    expect(options.toJson(), {
      'regex': true,
      'wholeWord': true,
      'include': '*.rs',
      'exclude': 'generated/**',
    });
    expect(client.requests, [0]);
    client.responses[0].complete(
      MobileWorkspaceContentCursorPage(
        result: MobileWorkspaceContentSearchResult(
          items: [_hit(10)],
          scannedFiles: 2,
          skippedFiles: 0,
          limited: true,
          omittedMatches: 1,
          pathFilteredFiles: 3,
        ),
        totalMatches: 1,
        done: true,
      ),
    );
    await tester.pumpAndSettle();
    final stats = find.byKey(const ValueKey('workspace-content-filter-stats'));
    await tester.ensureVisible(stats);
    expect(find.textContaining('3 files filtered by path'), findsOneWidget);
    expect(find.textContaining('1 matches omitted'), findsOneWidget);
    expect(client.cancelled, [_id]);
    await tester.enterText(
      find.byKey(const ValueKey('workspace-search-include')),
      '*.dart',
    );
    await tester.pump();
    expect(
      find.byKey(const ValueKey('workspace-content-filter-stats')),
      findsNothing,
    );
    expect(tester.takeException(), isNull);
  });

  test('advanced counters and echoed options reject invalid data', () {
    const options = MobileWorkspaceContentSearchOptions(
      regex: true,
      include: '*.rs',
    );
    expect(options.matchesEcho(options.toJson()), isTrue);
    expect(options.matchesEcho({...options.toJson(), 'regex': false}), isFalse);
    expect(
      options.matchesEcho({...options.toJson(), 'unknown': false}),
      isFalse,
    );
    expect(
      const MobileWorkspaceContentSearchOptions(include: 'a\nb').validPaths,
      isFalse,
    );
    final json = <String, Object?>{
      'items': [],
      'scannedFiles': 0,
      'skippedFiles': 0,
      'limited': true,
      'omittedMatches': 1,
      'pathFilteredFiles': 3,
    };
    expect(MobileWorkspaceContentSearchResult.fromJson(json).omittedMatches, 1);
    expect(
      () => MobileWorkspaceContentSearchResult.fromJson({
        ...json,
        'omittedMatches': 4001,
      }),
      throwsFormatException,
    );
    expect(
      () => MobileWorkspaceContentSearchResult.fromJson({
        ...json,
        'pathFilteredFiles': -1,
      }),
      throwsFormatException,
    );
  });

  test('index counters are optional but strictly bounded', () {
    final json = <String, Object?>{
      'items': [],
      'scannedFiles': 3,
      'skippedFiles': 0,
      'limited': false,
      'readBytes': 1024,
      'indexSkippedFiles': 2,
    };
    final result = MobileWorkspaceContentSearchResult.fromJson(json);
    expect(result.readBytes, 1024);
    expect(result.indexSkippedFiles, 2);
    for (final invalid in [
      {'readBytes': -1},
      {'readBytes': 256 * 1024 * 1024 + 1},
      {'indexSkippedFiles': 4},
      {'indexSkippedFiles': null},
      {'readBytes': '1024'},
    ]) {
      expect(
        () =>
            MobileWorkspaceContentSearchResult.fromJson({...json, ...invalid}),
        throwsFormatException,
      );
    }
    expect(
      MobileWorkspaceContentSearchResult.fromJson({
        ...json,
        'readBytes': null,
        'indexSkippedFiles': null,
      }).readBytes,
      isNull,
    );
  });

  testWidgets('index counters accumulate and decreasing pages are rejected', (
    tester,
  ) async {
    final client = _FakeCursor();
    await _open(tester, client);
    client.responses[0].complete(
      _page([10], 1, scanned: 4, readBytes: 1024, indexSkippedFiles: 3),
    );
    await tester.pumpAndSettle();
    expect(
      find.text('Index avoided reading 3 files · 1.0 KiB read'),
      findsOneWidget,
    );
    await tester.tap(find.text('Load more results'));
    await tester.pump();
    client.responses[1].complete(
      _page([20], 2, scanned: 5, readBytes: 512, indexSkippedFiles: 3),
    );
    await tester.pumpAndSettle();
    expect(find.textContaining('Page unavailable'), findsOneWidget);
    expect(find.text('Line 20 · Column 1'), findsNothing);
    await tester.tap(find.text('Retry page'));
    await tester.pump();
    expect(client.requests, [0, 1, 1]);
    client.responses[2].complete(
      _page(
        [20],
        2,
        scanned: 6,
        done: true,
        readBytes: 2048,
        indexSkippedFiles: 4,
      ),
    );
    await tester.pumpAndSettle();
    expect(
      find.text('Index avoided reading 4 files · 2.0 KiB read'),
      findsOneWidget,
    );
    expect(find.text('Line 20 · Column 1'), findsOneWidget);
  });

  testWidgets(
    'pulls empty pages then appends hits, cancels active next and ignores late response',
    (tester) async {
      final client = _FakeCursor();
      await _open(tester, client);
      expect(find.text('Regex (.*)'), findsNothing);
      expect(client.starts, [('ws', 'needle', false)]);
      expect(client.requests, [0]);
      client.responses[0].complete(_page([], 0, scanned: 2));
      await tester.pump();
      expect(client.requests, [0, 1]);
      client.responses[1].complete(_page([10], 1, scanned: 3));
      await tester.pumpAndSettle();
      expect(find.text('Line 10 · Column 1'), findsOneWidget);
      expect(find.text('Load more results'), findsOneWidget);
      await tester.tap(find.text('Load more results'));
      await tester.pump();
      expect(client.requests, [0, 1, 2]);
      client.responses[2].complete(_page([20], 2, scanned: 4));
      await tester.pumpAndSettle();
      expect(find.text('Line 10 · Column 1'), findsOneWidget);
      expect(find.text('Line 20 · Column 1'), findsOneWidget);
      await tester.tap(find.text('Load more results'));
      await tester.pump();
      expect(client.requests, [0, 1, 2, 3]);
      await tester.tap(find.byTooltip('Cancel workspace search'));
      await tester.pump();
      expect(client.cancelled, [_id]);
      client.responses[3].complete(_page([30], 3, scanned: 5));
      await tester.pumpAndSettle();
      expect(find.text('Line 30 · Column 1'), findsNothing);
      expect(find.textContaining('2 partial matches'), findsOneWidget);
      expect(find.text('Load more results'), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'progress-only pages preserve loaded rows and continue sequentially',
    (tester) async {
      final client = _FakeCursor();
      await _open(tester, client);
      client.responses[0].complete(_page([10], 1, scanned: 1));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Load more results'));
      await tester.pump();
      client.responses[1].complete(_page([], 1, scanned: 1025));
      await tester.pump();
      expect(client.requests, [0, 1, 2]);
      expect(find.text('Line 10 · Column 1'), findsOneWidget);
      client.responses[2].complete(_page([], 1, scanned: 2049));
      await tester.pump();
      expect(client.requests, [0, 1, 2, 3]);
      expect(find.text('Line 10 · Column 1'), findsOneWidget);
      client.responses[3].complete(_page([20], 2, scanned: 2050, done: true));
      await tester.pumpAndSettle();
      expect(find.text('Line 10 · Column 1'), findsOneWidget);
      expect(find.text('Line 20 · Column 1'), findsOneWidget);
      expect(client.cancelled, [_id]);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('late start is cancelled after changing the query', (
    tester,
  ) async {
    final client = _FakeCursor()
      ..pendingStart = Completer<MobileWorkspaceContentCursorSession>();
    await _open(tester, client);
    await tester.enterText(find.byType(TextField), 'new query');
    await tester.pump();
    client.pendingStart!.complete(_session);
    await tester.pumpAndSettle();
    expect(client.cancelled, [_id]);
    expect(client.requests, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('completed cursor is released and final results stay visible', (
    tester,
  ) async {
    final client = _FakeCursor();
    await _open(tester, client);
    client.responses[0].complete(_page([42], 1, done: true));
    await tester.pumpAndSettle();
    expect(client.cancelled, [_id]);
    expect(find.text('Line 42 · Column 1'), findsOneWidget);
    expect(find.text('Load more results'), findsNothing);
    expect(find.byTooltip('Cancel workspace search'), findsNothing);
  });

  test(
    'cursor RPC negotiates capability and verifies echoed identity and page',
    () async {
      final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      final sockets = <WebSocket>[];
      final requests = <Map<String, Object?>>[];
      var mismatch = false;
      var mismatchOptions = false;
      addTearDown(() async {
        for (final socket in sockets) {
          await socket.close();
        }
        await server.close(force: true);
      });
      server.listen((request) async {
        final socket = await WebSocketTransformer.upgrade(request);
        sockets.add(socket);
        socket.listen((raw) {
          final req = jsonDecode(raw as String) as Map<String, Object?>;
          requests.add(req);
          final result = switch (req['type']) {
            'mobile.hello' => <String, Object?>{
              'runtimeCapabilities': [
                mobileCodexWorkspaceFilesCapability,
                mobileWorkspaceContentSearchCapability,
                mobileWorkspaceContentCursorCapability,
                mobileWorkspaceContentOptionsCapability,
              ],
            },
            'mobile.workspaceContent.start' => <String, Object?>{
              'sessionId': _id,
              'workspaceId': 'ws',
              'query': 'needle',
              'caseSensitive': true,
              if ((req['payload'] as Map).containsKey('options'))
                'options': mismatchOptions
                    ? const MobileWorkspaceContentSearchOptions().toJson()
                    : (req['payload'] as Map)['options'],
            },
            'mobile.workspaceContent.next' => <String, Object?>{
              'sessionId': _id,
              'workspaceId': 'ws',
              'page': mismatch ? 1 : 0,
              'items': [],
              'scannedFiles': 4,
              'skippedFiles': 0,
              'limited': false,
              'done': false,
              'totalMatches': 0,
            },
            'mobile.workspaceContent.cancel' => <String, Object?>{
              'sessionId': _id,
              'cancelled': !mismatch,
            },
            _ => <String, Object?>{},
          };
          socket.add(
            jsonEncode({'id': req['id'], 'ok': true, 'payload': result}),
          );
        });
      });
      final client = await MobileRuntimeClient.connect(
        'ws://${server.address.address}:${server.port}',
      );
      addTearDown(client.dispose);
      expect(client.supportsWorkspaceContentCursor, false);
      await expectLater(
        client.startWorkspaceContentCursor(
          workspaceId: 'ws',
          query: 'needle',
          caseSensitive: true,
        ),
        throwsUnsupportedError,
      );
      await client.authenticate(deviceId: 'phone', deviceToken: 'token');
      expect(client.supportsWorkspaceContentCursor, true);
      expect(client.supportsWorkspaceContentOptions, true);
      final session = await client.startWorkspaceContentCursor(
        workspaceId: 'ws',
        query: 'needle',
        caseSensitive: true,
      );
      expect(session.id, _id);
      expect(requests.last['payload'], {
        'workspaceId': 'ws',
        'query': 'needle',
        'caseSensitive': true,
      });
      mismatch = true;
      await expectLater(
        client.nextWorkspaceContentCursor(session, 0),
        throwsFormatException,
      );
      await expectLater(
        client.cancelWorkspaceContentCursor(session),
        throwsFormatException,
      );
      mismatch = false;
      final page = await client.nextWorkspaceContentCursor(session, 0);
      expect(page.done, false);
      expect(page.result.scannedFiles, 4);
      expect(requests.last['payload'], {
        'sessionId': _id,
        'workspaceId': 'ws',
        'page': 0,
      });
      await client.cancelWorkspaceContentCursor(session);
      expect(requests.last['payload'], {'sessionId': _id});
      const options = MobileWorkspaceContentSearchOptions(
        regex: true,
        wholeWord: true,
        include: '*.rs',
        exclude: 'tests/**',
      );
      final advanced = await client.startWorkspaceContentWithOptions(
        workspaceId: 'ws',
        query: 'needle',
        caseSensitive: true,
        options: options,
      );
      expect(advanced.id, _id);
      expect(requests.last['payload'], {
        'workspaceId': 'ws',
        'query': 'needle',
        'caseSensitive': true,
        'options': options.toJson(),
      });
      mismatchOptions = true;
      await expectLater(
        client.startWorkspaceContentWithOptions(
          workspaceId: 'ws',
          query: 'needle',
          caseSensitive: true,
          options: options,
        ),
        throwsFormatException,
      );
      expect(requests.last['type'], 'mobile.workspaceContent.cancel');
    },
  );
}
