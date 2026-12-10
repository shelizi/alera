import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename_cursor_search.dart';
import 'package:flutter_test/flutter_test.dart';

const _id = '12345678-1234-1234-1234-123456789abc';
const _other = '12345678-1234-1234-1234-123456789abd';

Map<String, Object?> _json({
  String id = _id,
  String workspace = 'ws',
  String query = 'needle',
  int page = 0,
  bool more = false,
  bool hidden = false,
  List<String> paths = const ['src/needle.txt'],
  int scanned = 100,
}) => {
  'sessionId': id,
  'workspaceId': workspace,
  'query': query,
  'showHidden': hidden,
  'page': page,
  'hasMore': more,
  'scannedDirectories': page + 1,
  'scannedEntries': scanned,
  'items': [
    for (final path in paths)
      {
        'relativePath': path,
        'name': path.split('/').last,
        'isDirectory': false,
        'sizeBytes': 5,
        'modifiedAtMs': 123,
      },
  ],
};

class _Cursor implements MobileWorkspaceFilenameCursorClient {
  final calls = <String>[];
  final starts = <Completer<MobileWorkspaceFilenameCursorPage>>[];
  final nexts = <Completer<MobileWorkspaceFilenameCursorPage>>[];
  @override
  bool get supportsWorkspaceFilenameCursor => true;
  @override
  bool get supportsWorkspaceFilenameRefresh => true;
  @override
  Future<MobileWorkspaceFilenameCursorPage> startWorkspaceFilenameCursor({
    required String workspaceId,
    required String query,
    required bool showHidden,
    bool fresh = false,
  }) {
    calls.add(fresh ? 'fresh:$query' : 'start:$query');
    final pending = Completer<MobileWorkspaceFilenameCursorPage>();
    starts.add(pending);
    return pending.future;
  }

  @override
  Future<MobileWorkspaceFilenameCursorPage> nextWorkspaceFilenameCursor(
    MobileWorkspaceFilenameCursorPage previous,
  ) {
    calls.add('next:${previous.page + 1}');
    final pending = Completer<MobileWorkspaceFilenameCursorPage>();
    nexts.add(pending);
    return pending.future;
  }

  @override
  Future<void> cancelWorkspaceFilenameCursor(String sessionId) async {
    calls.add('cancel:$sessionId');
  }
}

MobileWorkspaceFilenameCursorSearch _search(_Cursor client, String query) =>
    MobileWorkspaceFilenameCursorSearch(
      client: client,
      workspaceId: 'ws',
      query: query,
      showHidden: false,
    );

Future<void> _turn() => Future<void>.delayed(Duration.zero);

void main() {
  test(
    'filename page validates metadata, query, count and protected paths',
    () {
      final page = MobileWorkspaceFilenameCursorPage.fromJson(_json());
      expect(page.items.single.relativePath, 'src/needle.txt');
      expect(page.items.single.modifiedAtMs, 123);
      for (final path in [
        '/needle.txt',
        '../needle.txt',
        '.git/needle.txt',
        'a\\needle.txt',
        'a:needle.txt',
        'src/other.txt',
        'a//needle.txt',
      ]) {
        expect(
          () =>
              MobileWorkspaceFilenameCursorPage.fromJson(_json(paths: [path])),
          throwsFormatException,
        );
      }
      expect(
        () => MobileWorkspaceFilenameCursorPage.fromJson(
          _json(paths: ['needle.txt', 'needle.txt']),
        ),
        throwsFormatException,
      );
      expect(
        () => MobileWorkspaceFilenameCursorPage.fromJson(
          _json(paths: [for (var i = 0; i < 51; i++) 'needle$i.txt']),
        ),
        throwsFormatException,
      );
      expect(
        () => MobileWorkspaceFilenameCursorPage.fromJson(
          _json()..['hasMore'] = 'yes',
        ),
        throwsFormatException,
      );
      expect(
        () => MobileWorkspaceFilenameCursorPage.fromJson(
          _json()..['scannedEntries'] = 0,
        ),
        throwsFormatException,
      );
    },
  );

  test('first page and final page require no extra RPC', () async {
    final client = _Cursor();
    final search = _search(client, 'needle');
    final first = search.next(isCurrent: () => true);
    await _turn();
    client.starts.single.complete(
      MobileWorkspaceFilenameCursorPage.fromJson(_json(more: true)),
    );
    expect((await first).single.relativePath, 'src/needle.txt');
    expect(search.hasMore, true);
    final second = search.next(isCurrent: () => true);
    await _turn();
    client.nexts.single.complete(
      MobileWorkspaceFilenameCursorPage.fromJson(
        _json(page: 1, paths: ['other/needle.txt']),
      ),
    );
    expect((await second).single.relativePath, 'other/needle.txt');
    expect(search.hasMore, false);
    await search.close();
    expect(client.calls, ['start:needle', 'next:1']);
  });

  test(
    'rapid query change cancels late start before opening next cursor',
    () async {
      final client = _Cursor();
      final old = _search(client, 'needle');
      final latest = _search(client, 'new');
      final first = old.next(isCurrent: () => true);
      await _turn();
      final closing = old.close();
      final second = latest.next(isCurrent: () => true);
      await _turn();
      expect(client.calls, ['start:needle']);
      client.starts.first.complete(
        MobileWorkspaceFilenameCursorPage.fromJson(_json(more: true)),
      );
      expect(await first, isEmpty);
      await closing;
      await _turn();
      expect(client.calls, ['start:needle', 'cancel:$_id', 'start:new']);
      client.starts.last.complete(
        MobileWorkspaceFilenameCursorPage.fromJson(
          _json(id: _other, query: 'new', paths: ['new.txt']),
        ),
      );
      expect((await second).single.relativePath, 'new.txt');
    },
  );

  test('duplicate on a later page stops search and releases cursor', () async {
    final client = _Cursor();
    final search = _search(client, 'needle');
    final first = search.next(isCurrent: () => true);
    await _turn();
    client.starts.single.complete(
      MobileWorkspaceFilenameCursorPage.fromJson(_json(more: true)),
    );
    await first;
    final second = search.next(isCurrent: () => true);
    final expectation = expectLater(second, throwsFormatException);
    await _turn();
    client.nexts.single.complete(
      MobileWorkspaceFilenameCursorPage.fromJson(_json(page: 1)),
    );
    await expectation;
    expect(search.hasMore, false);
    expect(client.calls, ['start:needle', 'next:1', 'cancel:$_id']);
  });

  test(
    'real runtime negotiates new capability and rejects mismatched pages',
    () async {
      final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      final sockets = <WebSocket>[];
      final requests = <Map<String, Object?>>[];
      var mismatch = false;
      var acknowledgeFresh = true;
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
                mobileWorkspaceDirectoryBrowseCapability,
                mobileWorkspaceFilenameCursorCapability,
                mobileWorkspaceFilenameRefreshCapability,
              ],
            },
            'mobile.workspaceFilename.start' =>
              _json(more: true)
                ..['fresh'] =
                    acknowledgeFresh &&
                    (req['payload'] as Map)['fresh'] == true,
            'mobile.workspaceFilename.next' => _json(
              page: mismatch ? 2 : 1,
              paths: ['other/needle.txt'],
            ),
            'mobile.workspaceFilename.cancel' => <String, Object?>{
              'sessionId': _id,
              'cancelled': true,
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
      expect(client.supportsWorkspaceFilenameCursor, false);
      await expectLater(
        client.startWorkspaceFilenameCursor(
          workspaceId: 'ws',
          query: 'needle',
          showHidden: false,
        ),
        throwsUnsupportedError,
      );
      await client.authenticate(deviceId: 'phone', deviceToken: 'token');
      expect(client.supportsWorkspaceFilenameCursor, true);
      expect(client.supportsWorkspaceFilenameRefresh, true);
      final first = await client.startWorkspaceFilenameCursor(
        workspaceId: 'ws',
        query: 'needle',
        showHidden: false,
      );
      expect(requests.last['payload'], {
        'workspaceId': 'ws',
        'query': 'needle',
        'showHidden': false,
      });
      mismatch = true;
      await expectLater(
        client.nextWorkspaceFilenameCursor(first),
        throwsFormatException,
      );
      mismatch = false;
      final second = await client.nextWorkspaceFilenameCursor(first);
      expect(second.items.single.relativePath, 'other/needle.txt');
      expect(requests.last['payload'], {
        'workspaceId': 'ws',
        'sessionId': _id,
        'page': 1,
      });
      await client.cancelWorkspaceFilenameCursor(_id);
      expect(requests.last['type'], 'mobile.workspaceFilename.cancel');
      acknowledgeFresh = false;
      await expectLater(
        client.startWorkspaceFilenameCursor(
          workspaceId: 'ws',
          query: 'needle',
          showHidden: false,
          fresh: true,
        ),
        throwsFormatException,
      );
      expect(requests.last['type'], 'mobile.workspaceFilename.cancel');
      acknowledgeFresh = true;
      await client.startWorkspaceFilenameCursor(
        workspaceId: 'ws',
        query: 'needle',
        showHidden: false,
        fresh: true,
      );
      expect(requests.last['payload'], {
        'workspaceId': 'ws',
        'query': 'needle',
        'showHidden': false,
        'fresh': true,
      });
      await client.cancelWorkspaceFilenameCursor(_id);
    },
  );
}
