import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('discard review rejects invalid snapshot identities', () {
    expect(
      () => MobileGitDiscardReview.fromJson({
        'workspaceId': 'ws',
        'relativePath': 'a.txt',
        'token': 'invalid',
      }),
      throwsFormatException,
    );
  });

  test(
    'discard RPC verifies capability, review identity and confirmation',
    () async {
      final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      final sockets = <WebSocket>[];
      final requests = <Map<String, Object?>>[];
      final snapshot = 'a' * 64;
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
              'runtimeCapabilities': [mobileWorkspaceGitDiscardCapability],
            },
            'mobile.workspaceGit.discardReview' => <String, Object?>{
              'workspaceId': 'ws',
              'relativePath': mismatch ? 'other.txt' : 'a.txt',
              'token': snapshot,
            },
            'mobile.workspaceGit.discard' => <String, Object?>{
              'workspaceId': 'ws',
              'relativePath': mismatch ? 'other.txt' : 'a.txt',
              'discarded': true,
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
      expect(client.supportsWorkspaceGitDiscard, false);
      await expectLater(
        client.reviewWorkspaceGitDiscard('ws', 'a.txt'),
        throwsUnsupportedError,
      );
      await client.authenticate(deviceId: 'phone', deviceToken: 'token');
      expect(client.supportsWorkspaceGitDiscard, true);
      mismatch = true;
      await expectLater(
        client.reviewWorkspaceGitDiscard('ws', 'a.txt'),
        throwsStateError,
      );
      mismatch = false;
      final review = await client.reviewWorkspaceGitDiscard('ws', 'a.txt');
      expect(requests.last['payload'], {
        'workspaceId': 'ws',
        'relativePath': 'a.txt',
      });
      mismatch = true;
      await expectLater(
        client.discardWorkspaceGitChanges(review),
        throwsStateError,
      );
      mismatch = false;
      await client.discardWorkspaceGitChanges(review);
      expect(requests.last['payload'], {
        'workspaceId': 'ws',
        'relativePath': 'a.txt',
        'expectedToken': snapshot,
        'confirmed': true,
      });
    },
  );
}
