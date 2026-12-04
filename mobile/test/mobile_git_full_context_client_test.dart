import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final advertised in [false, true]) {
    test(
      'full context capability advertised=$advertised and mode acknowledgement',
      () async {
        final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
        final sockets = <WebSocket>[];
        final requests = <Map<String, Object?>>[];
        var acknowledge = false;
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
            requests.add(message);
            final type = message['type'];
            final payload = <String, Object?>{
              if (type == 'mobile.hello')
                'runtimeCapabilities': [
                  mobileWorkspaceGitCompareCapability,
                  mobileWorkspaceFileDiffCapability,
                  if (advertised) mobileWorkspaceGitFullContextCapability,
                ]
              else ...{
                'relativePath': 'src/a.dart',
                if (type == 'mobile.workspaceGit.revisionPatch') ...{
                  'baseCommit': 'base',
                  'targetCommit': 'target',
                },
                'patch': '@@ -1,2 +1,2 @@\n before\n-old\n+new',
                'truncated': false,
                if (acknowledge) 'fullContext': true,
              },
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
        expect(client.supportsWorkspaceGitFullContext, advertised);
        final ordinary = await client.diffWorkspaceFile(
          workspaceId: 'ws',
          relativePath: 'src/a.dart',
        );
        expect(ordinary.fullContext, false);
        expect(
          (requests.last['payload'] as Map).containsKey('fullContext'),
          false,
        );
        Future<Object?> worktree() => client.diffWorkspaceFileFullContext(
          workspaceId: 'ws',
          relativePath: 'src/a.dart',
        );
        Future<Object?> revision() =>
            client.loadWorkspaceGitRevisionFullContext(
              workspaceId: 'ws',
              baseCommit: 'base',
              targetCommit: 'target',
              relativePath: 'src/a.dart',
            );
        if (!advertised) {
          final count = requests.length;
          await expectLater(worktree(), throwsUnsupportedError);
          await expectLater(revision(), throwsUnsupportedError);
          expect(requests, hasLength(count));
        } else {
          await expectLater(worktree(), throwsStateError);
          await expectLater(revision(), throwsStateError);
          acknowledge = true;
          final full = await client.diffWorkspaceFileFullContext(
            workspaceId: 'ws',
            relativePath: 'src/a.dart',
          );
          expect(full.fullContext, true);
          expect(requests.last['payload'], {
            'workspaceId': 'ws',
            'relativePath': 'src/a.dart',
            'fullContext': true,
          });
          final historical = await client.loadWorkspaceGitRevisionFullContext(
            workspaceId: 'ws',
            baseCommit: 'base',
            targetCommit: 'target',
            relativePath: 'src/a.dart',
          );
          expect(historical.fullContext, true);
          expect(requests.last['payload'], {
            'workspaceId': 'ws',
            'baseCommit': 'base',
            'targetCommit': 'target',
            'relativePath': 'src/a.dart',
            'fullContext': true,
          });
        }
      },
    );
  }
}
