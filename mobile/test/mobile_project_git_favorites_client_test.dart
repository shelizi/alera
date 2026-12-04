import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final advertised in [false, true]) {
    test(
      'shared favorites negotiation and scope binding ($advertised)',
      () async {
        final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
        final sockets = <WebSocket>[];
        final requests = <Map<String, Object?>>[];
        var wrongScope = false;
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
                type != 'mobile.gitFavorites.get' &&
                type != 'mobile.gitFavorites.compareAndSet') {
              return;
            }
            requests.add(message);
            final payload = <String, Object?>{
              if (type == 'mobile.hello')
                'runtimeCapabilities': [
                  if (advertised) mobileProjectGitFavoritesCapability,
                ]
              else ...{
                'scopeKey': wrongScope ? '["wrong",null]' : '["p1",null]',
                'branches': type == 'mobile.gitFavorites.compareAndSet'
                    ? (message['payload'] as Map)['value']
                    : ['main', 'origin/remote-only'],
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
        expect(client.supportsProjectGitFavorites, advertised);
        if (!advertised) {
          final count = requests.length;
          await expectLater(
            client.loadProjectGitFavorites('p1'),
            throwsUnsupportedError,
          );
          expect(requests, hasLength(count));
          return;
        }
        final current = await client.loadProjectGitFavorites('p1');
        expect(requests.last['type'], 'mobile.gitFavorites.get');
        expect(requests.last['payload'], {'projectId': 'p1'});
        final next = await client.compareAndSetProjectGitFavorites(
          projectId: 'p1',
          expected: current,
          value: [...current.branches, 'feature/alpha'],
        );
        expect(next.branches, ['main', 'origin/remote-only', 'feature/alpha']);
        expect(requests.last['type'], 'mobile.gitFavorites.compareAndSet');
        expect(requests.last['payload'], {
          'projectId': 'p1',
          'expectedScopeKey': '["p1",null]',
          'expected': ['main', 'origin/remote-only'],
          'value': ['main', 'origin/remote-only', 'feature/alpha'],
        });
        wrongScope = true;
        await expectLater(
          client.loadProjectGitFavorites('p1'),
          throwsFormatException,
        );
      },
    );
  }
}
