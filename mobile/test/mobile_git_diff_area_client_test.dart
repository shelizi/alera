import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final advertised in [false, true]) {
    test(
      'Git diff area capability and exact acknowledgement advertised=$advertised',
      () async {
        final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
        final sockets = <WebSocket>[];
        final requests = <Map<String, Object?>>[];
        String? acknowledgedArea;
        var wrongPath = false;
        var acknowledgeFull = false;
        var closing = false;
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
            if (closing) return;
            final message = jsonDecode(raw as String) as Map<String, Object?>;
            requests.add(message);
            final payload = <String, Object?>{
              if (message['type'] == 'mobile.hello')
                'runtimeCapabilities': [
                  mobileWorkspaceFileDiffCapability,
                  mobileWorkspaceGitFullContextCapability,
                  if (advertised) mobileWorkspaceGitDiffAreaCapability,
                ]
              else ...{
                'relativePath': wrongPath ? 'other.txt' : 'a.txt',
                'patch': '+new',
                'truncated': false,
                'fullContext': acknowledgeFull,
                'area': ?acknowledgedArea,
              },
            };
            // The runtime may send a final heartbeat while teardown closes
            // the loopback transport. Do not reply to a closing socket.
            if (socket.readyState == WebSocket.open) {
              socket.add(
                jsonEncode({
                  'id': message['id'],
                  'ok': true,
                  'payload': payload,
                }),
              );
            }
          });
        });
        final client = await MobileRuntimeClient.connect(
          'ws://${server.address.address}:${server.port}',
        );
        addTearDown(() async {
          closing = true;
          await client.dispose();
        });
        await client.authenticate(deviceId: 'phone', deviceToken: 'token');
        expect(client.supportsWorkspaceGitDiffArea, advertised);
        Future<MobileWorkspaceFileDiff> request({bool full = false}) =>
            client.diffWorkspaceFileArea(
              workspaceId: 'ws',
              relativePath: 'a.txt',
              area: MobileGitDiffArea.unstaged,
              fullContext: full,
            );
        if (!advertised) {
          final count = requests.length;
          await expectLater(request(), throwsUnsupportedError);
          expect(requests, hasLength(count));
          return;
        }
        await expectLater(request(), throwsStateError);
        acknowledgedArea = 'staged';
        await expectLater(request(), throwsStateError);
        acknowledgedArea = 'unstaged';
        wrongPath = true;
        await expectLater(request(), throwsStateError);
        wrongPath = false;
        expect((await request()).area, 'unstaged');
        await expectLater(request(full: true), throwsStateError);
        acknowledgeFull = true;
        final result = await request(full: true);
        expect(result.fullContext, true);
        expect(requests.last['payload'], {
          'workspaceId': 'ws',
          'relativePath': 'a.txt',
          'area': 'unstaged',
          'fullContext': true,
        });
      },
    );
  }
}
