import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';

final _head = 'a' * 40;
final _revision = 'b' * 40;
Map<String, Object?> _reply({bool fullContext = false}) => {
  'mode': 'latest',
  'workspaceId': 'ws',
  'instanceId': 'instance',
  'relativePath': 'src/main.rs',
  'headOid': _head,
  'revisionOid': _revision,
  'revisionSubject': 'Latest file change',
  'status': 'modified',
  'patch': '@@ -1 +1 @@\n-old\n+new',
  'truncated': false,
  'fullContext': fullContext,
  'branchFileExists': true,
  'worktreeFileExists': true,
  'branchBytes': 3,
  'worktreeBytes': 3,
  'worktreeSha256': 'd' * 64,
};

void main() {
  test('latest revision verifies scope and rejects a changed pinned HEAD', () {
    MobileGitFileLatestComparison decode(
      Map<String, Object?> json, {
      MobileGitFileLatestComparison? expected,
    }) => MobileGitFileLatestComparison.fromJson(
      json,
      workspaceId: 'ws',
      relativePath: 'src/main.rs',
      fullContext: false,
      expected: expected,
    );
    final initial = decode(_reply());
    expect(initial.headOid, _head);
    expect(initial.revisionOid, _revision);
    expect(initial.diff.status, MobileGitFileCompareStatus.modified);
    for (final invalid in [
      {'mode': 'compare'},
      {'relativePath': 'other.rs'},
      {'revisionOid': '0' * 40},
      {'branchFileExists': false},
      {
        'branch': {'name': 'main'},
      },
      {'worktreeBytes': 524289},
    ]) {
      expect(() => decode({..._reply(), ...invalid}), throwsFormatException);
    }
    for (final invalid in [
      {'headOid': 'c' * 40},
      {'revisionOid': 'c' * 40},
      {'instanceId': 'replacement'},
    ]) {
      expect(
        () => decode({..._reply(), ...invalid}, expected: initial),
        throwsFormatException,
      );
    }
  });

  for (final advertised in [false, true]) {
    test(
      'latest comparison capability and guarded context requests ($advertised)',
      () async {
        final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
        final sockets = <WebSocket>[];
        final requests = <Map<String, Object?>>[];
        var changed = false;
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
            if (type != 'mobile.hello' &&
                type != 'mobile.workspaceGit.fileCompare') {
              return;
            }
            requests.add(message);
            final input = message['payload'] as Map;
            final payload = type == 'mobile.hello'
                ? {
                    'runtimeCapabilities': [
                      mobileWorkspaceGitFileCompareCapability,
                      if (advertised) mobileWorkspaceGitFileLatestCapability,
                    ],
                  }
                : {
                    ..._reply(fullContext: input['fullContext'] == true),
                    if (changed) 'headOid': 'c' * 40,
                  };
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
        expect(client.supportsWorkspaceGitFileLatest, advertised);
        Future<MobileGitFileLatestComparison> load({
          MobileGitFileLatestComparison? expected,
        }) => client.compareWorkspaceGitFileLatest(
          'ws',
          relativePath: 'src/main.rs',
          fullContext: expected != null,
          expected: expected,
        );
        if (!advertised) {
          final count = requests.length;
          await expectLater(load(), throwsUnsupportedError);
          expect(requests.length, count);
          return;
        }
        final initial = await load();
        expect(requests.last['payload'], {
          'mode': 'latest',
          'workspaceId': 'ws',
          'relativePath': 'src/main.rs',
          'fullContext': false,
        });
        expect((await load(expected: initial)).diff.fullContext, isTrue);
        expect(requests.last['payload'], {
          'mode': 'latest',
          'workspaceId': 'ws',
          'relativePath': 'src/main.rs',
          'fullContext': true,
          'expectedInstanceId': 'instance',
          'expectedHeadOid': _head,
        });
        changed = true;
        await expectLater(load(expected: initial), throwsFormatException);
        expect((await load()).headOid, 'c' * 40);
      },
    );
  }
}
