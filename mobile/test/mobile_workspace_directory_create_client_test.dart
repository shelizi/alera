import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('directory creation requires advertised capability and sends a single parent and name', () async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final sockets = <WebSocket>[];
    final requests = <Map<String, Object?>>[];
    addTearDown(() async {
      for (final socket in sockets) {
        await socket.close();
      }
      await server.close(force: true);
    });
    final subscription = server.listen((request) async {
      final socket = await WebSocketTransformer.upgrade(request);
      sockets.add(socket);
      socket.listen((raw) {
        final message = jsonDecode(raw as String) as Map<String, Object?>;
        requests.add(message);
        final payload = message['payload'] as Map?;
        final conflict =
            message['type'] == 'mobile.workspaceDirectory.create' &&
            payload?['name'] == 'existing';
        socket.add(
          jsonEncode(<String, Object?>{
            'id': message['id'],
            'ok': !conflict,
            if (conflict) ...{
              'error': 'A file or folder with this name already exists',
              'errorCode': 'mobile_workspace_directory_exists',
            } else
              'payload': message['type'] == 'mobile.hello'
                  ? {
                      'runtimeCapabilities': [
                        mobileWorkspaceDirectoryCreateCapability,
                      ],
                    }
                  : {'relativePath': 'src/docs'},
          }),
        );
      });
    });
    addTearDown(subscription.cancel);
    final client = await MobileRuntimeClient.connect(
      'ws://${server.address.address}:${server.port}',
    );
    addTearDown(client.dispose);
    expect(client.supportsWorkspaceDirectoryCreate, isFalse);
    await expectLater(
      client.createWorkspaceDirectory(
        workspaceId: 'workspace-1',
        relativeDirectory: '',
        name: 'docs',
      ),
      throwsUnsupportedError,
    );
    expect(
      requests.where((r) => r['type'] == 'mobile.workspaceDirectory.create'),
      isEmpty,
    );
    await client.authenticate(deviceId: 'phone', deviceToken: 'token');
    expect(client.supportsWorkspaceDirectoryCreate, isTrue);
    expect(
      await client.createWorkspaceDirectory(
        workspaceId: 'workspace-1',
        relativeDirectory: 'src',
        name: 'docs',
      ),
      'src/docs',
    );
    expect(
      requests.singleWhere(
        (r) => r['type'] == 'mobile.workspaceDirectory.create',
      )['payload'],
      {
        'workspaceId': 'workspace-1',
        'relativeDirectory': 'src',
        'name': 'docs',
      },
    );
    await expectLater(
      client.createWorkspaceDirectory(
        workspaceId: 'workspace-1',
        relativeDirectory: 'src',
        name: 'existing',
      ),
      throwsA(
        isA<MobileRuntimeConflictException>().having(
          (e) => e.code,
          'code',
          'mobile_workspace_directory_exists',
        ),
      ),
    );
    await expectLater(
      client.createWorkspaceDirectory(
        workspaceId: 'workspace-1',
        relativeDirectory: '',
        name: 'x' * 256,
      ),
      throwsArgumentError,
    );
    expect(
      requests
          .where((r) => r['type'] == 'mobile.workspaceDirectory.create')
          .length,
      2,
    );
  });
}
