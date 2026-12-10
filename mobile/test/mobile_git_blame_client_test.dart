import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';

final _head = 'a' * 40;
final _hash = 'b' * 64;
final _fingerprint = 'c' * 64;
Map<String, Object?> _line(int number, {bool committed = true}) => {
  'line': number,
  'text': 'line $number',
  'textTruncated': false,
  'commitId': committed ? _head : null,
  'author': committed ? 'Alice' : null,
  'summary': committed ? 'Create file' : null,
  'timestamp': committed ? 1700000000 : null,
  'originPath': committed ? 'src/main.rs' : null,
  'originLine': committed ? number : null,
  'boundary': committed,
};
Map<String, Object?> _page({String version = 'saved', int offset = 0}) => {
  'mode': 'lines',
  'workspaceId': 'ws',
  'instanceId': 'instance',
  'relativePath': 'src/main.rs',
  'version': version,
  'headOid': _head,
  'snapshotSha256': _hash,
  'totalLines': 3,
  'lines': offset == 0
      ? [_line(1), _line(2, committed: version == 'head')]
      : [_line(3)],
  'nextCursor': offset == 0 ? {'offset': 2, 'fingerprint': _fingerprint} : null,
};
Map<String, Object?> _detail() => {
  'mode': 'commit',
  'workspaceId': 'ws',
  'instanceId': 'instance',
  'relativePath': 'src/main.rs',
  'headOid': _head,
  'originPath': 'src/main.rs',
  'entry': {
    'id': _head,
    'summary': 'Create file',
    'message': 'Create file',
    'author': 'Alice',
    'timestamp': 1700000000,
    'parents': [],
    'changesAgainst': [null],
  },
};
MobileGitBlamePage _decode(
  Map<String, Object?> json, {
  MobileGitBlameVersion version = MobileGitBlameVersion.saved,
  MobileGitBlameCursor? cursor,
}) => MobileGitBlamePage.fromJson(
  json,
  workspaceId: 'ws',
  relativePath: 'src/main.rs',
  version: version,
  cursor: cursor,
);

void main() {
  test(
    'blame verifies line numbers, committed identity, origin and snapshot',
    () {
      final initial = _decode(_page());
      expect(initial.lines.first.author, 'Alice');
      expect(initial.lines.last.committed, isFalse);
      expect(initial.lines.last.canOpenCommit, isFalse);
      final next = _decode(_page(offset: 2), cursor: initial.nextCursor);
      expect(initial.append(next).lines.map((l) => l.line), [1, 2, 3]);
      for (final mismatch in [
        {'instanceId': 'other'},
        {'headOid': 'd' * 40},
        {'snapshotSha256': 'd' * 64},
      ]) {
        final changed = _decode({
          ..._page(offset: 2),
          ...mismatch,
        }, cursor: initial.nextCursor);
        expect(() => initial.append(changed), throwsStateError);
      }
      expect(
        () => _decode({
          ..._page(),
          'lines': [_line(2), _line(3)],
        }),
        throwsFormatException,
      );
      expect(
        () => _decode({
          ..._page(),
          'lines': [
            {..._line(1), 'originPath': '../file'},
            _line(2),
          ],
        }),
        throwsFormatException,
      );
      expect(
        () => _decode({
          ..._page(version: 'head'),
          'lines': [_line(1), _line(2, committed: false)],
        }, version: MobileGitBlameVersion.head),
        throwsFormatException,
      );
      expect(
        decodeMobileGitBlameCommit(
          _detail(),
          initial,
          initial.lines.first,
        ).commit.id,
        _head,
      );
      expect(
        () => decodeMobileGitBlameCommit(
          {..._detail(), 'originPath': 'other.rs'},
          initial,
          initial.lines.first,
        ),
        throwsFormatException,
      );
      expect(
        () =>
            decodeMobileGitBlameCommit(_detail(), initial, initial.lines.last),
        throwsFormatException,
      );
      expect(
        MobileGitBlameCursor.fromJson({
          'offset': 6000,
          'fingerprint': _fingerprint,
        }).offset,
        6000,
      );
    },
  );

  for (final advertised in [false, true]) {
    test(
      'negotiated blame RPC verifies exact snapshot and commit ($advertised)',
      () async {
        final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
        final sockets = <WebSocket>[];
        final requests = <Map<String, Object?>>[];
        var wrong = false;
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
            final message = jsonDecode(raw as String) as Map<String, Object?>;
            final type = message['type'];
            if (type != 'mobile.hello' && type != 'mobile.workspaceGit.blame') {
              return;
            }
            requests.add(message);
            final input = message['payload'] as Map;
            final payload = type == 'mobile.hello'
                ? {
                    'runtimeCapabilities': [
                      mobileWorkspaceGitBranchHistoryCapability,
                      mobileWorkspaceGitCompareCapability,
                      mobileWorkspaceGitFileHistoryCapability,
                      if (advertised) mobileWorkspaceGitBlameCapability,
                    ],
                  }
                : input['mode'] == 'lines'
                ? _page(
                    version: input['version'] as String,
                    offset: (input['cursor'] as Map?)?['offset'] as int? ?? 0,
                  )
                : {..._detail(), if (wrong) 'headOid': 'd' * 40};
            socket.add(
              jsonEncode({'id': message['id'], 'ok': true, 'payload': payload}),
            );
          });
        });
        final client = await MobileRuntimeClient.connect(
          'ws://${server.address.address}:${server.port}',
        );
        addTearDown(client.dispose);
        await client.authenticate(deviceId: 'phone', deviceToken: 'token');
        expect(client.supportsWorkspaceGitBlame, advertised);
        Future<MobileGitBlamePage> load([MobileGitBlameCursor? cursor]) =>
            client.loadWorkspaceGitBlame(
              'ws',
              relativePath: 'src/main.rs',
              version: MobileGitBlameVersion.saved,
              cursor: cursor,
            );
        if (!advertised) {
          final count = requests.length;
          await expectLater(load(), throwsUnsupportedError);
          expect(requests.length, count);
          return;
        }
        final page = await load();
        expect(requests.last['payload'], {
          'mode': 'lines',
          'workspaceId': 'ws',
          'relativePath': 'src/main.rs',
          'version': 'saved',
        });
        expect((await load(page.nextCursor)).lines.single.line, 3);
        expect(
          (await client.loadWorkspaceGitBlameCommit(
            page,
            page.lines.first,
          )).commit.id,
          _head,
        );
        expect(requests.last['payload'], {
          'mode': 'commit',
          'workspaceId': 'ws',
          'relativePath': 'src/main.rs',
          'expectedInstanceId': 'instance',
          'expectedHeadOid': _head,
          'commitId': _head,
          'originPath': 'src/main.rs',
        });
        wrong = true;
        await expectLater(
          client.loadWorkspaceGitBlameCommit(page, page.lines.first),
          throwsFormatException,
        );
        final count = requests.length;
        await expectLater(
          client.loadWorkspaceGitBlameCommit(page, page.lines.last),
          throwsArgumentError,
        );
        expect(requests.length, count);
      },
    );
  }
}
