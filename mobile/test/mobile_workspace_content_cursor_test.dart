import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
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

void main() {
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
              ],
            },
            'mobile.workspaceContent.start' => <String, Object?>{
              'sessionId': _id,
              'workspaceId': 'ws',
              'query': 'needle',
              'caseSensitive': true,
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
    },
  );
}
