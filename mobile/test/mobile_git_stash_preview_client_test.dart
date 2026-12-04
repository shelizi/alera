import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test(
    'stash preview RPC checks capability and exact response identity',
    () async {
      final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      final sockets = <WebSocket>[];
      final requests = <Map<String, Object?>>[];
      final oid = 'b' * 40;
      var wrongWorkspace = false;
      var wrongOid = false;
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
              'runtimeCapabilities': [mobileWorkspaceGitStashPreviewCapability],
            },
            'mobile.workspaceGit.stashPreview' => <String, Object?>{
              'workspaceId': wrongWorkspace ? 'other' : 'ws',
              'oid': wrongOid ? 'c' * 40 : oid,
              'stagedPatch': '+staged',
              'unstagedPatch': '+working',
              'stagedTruncated': false,
              'unstagedTruncated': true,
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
      expect(client.supportsWorkspaceGitStashPreview, false);
      await expectLater(
        client.previewWorkspaceGitStash('ws', oid),
        throwsUnsupportedError,
      );
      await client.authenticate(deviceId: 'phone', deviceToken: 'token');
      expect(client.supportsWorkspaceGitStashPreview, true);
      final count = requests.length;
      await expectLater(
        client.previewWorkspaceGitStash('ws', 'stash@{0}'),
        throwsArgumentError,
      );
      expect(requests, hasLength(count));
      wrongWorkspace = true;
      await expectLater(
        client.previewWorkspaceGitStash('ws', oid),
        throwsStateError,
      );
      wrongWorkspace = false;
      wrongOid = true;
      await expectLater(
        client.previewWorkspaceGitStash('ws', oid),
        throwsStateError,
      );
      wrongOid = false;
      final preview = await client.previewWorkspaceGitStash('ws', oid);
      expect(preview.stagedPatch, '+staged');
      expect(preview.unstagedPatch, '+working');
      expect(preview.unstagedTruncated, true);
      expect(requests.last['payload'], {'workspaceId': 'ws', 'stashOid': oid});
    },
  );
}
