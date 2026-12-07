import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('native recovery validates review, exact move receipt and scoped restore', () async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final sockets = <WebSocket>[];
    final requests = <Map<String, Object?>>[];
    final item = <String, Object?>{
      'id': '01234567-89ab-cdef-0123-456789abcdef',
      'relativePath': 'assets', 'sha256': 'a' * 64, 'sizeBytes': 5,
      'deletedAtMs': 42, 'isDirectory': true, 'entryCount': 2, 'storage': 'native',
    };
    var wrong = false;
    var crossCapability = true;
    var pending = false;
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
        final command = jsonDecode(raw as String) as Map<String, Object?>;
        requests.add(command);
        final payload = Map<String, Object?>.from(command['payload'] as Map);
        final response = switch (command['type']) {
          'mobile.hello' => {'runtimeCapabilities': [
            mobileWorkspaceNativeTrashCapability,
            if (crossCapability) mobileWorkspaceCrossVolumeTrashCapability,
          ]},
          'mobile.workspaceRecovery.review' => {
            'workspaceId': payload['workspaceId'], 'relativePath': 'assets',
            'isDirectory': true, 'entryCount': 2, 'sizeBytes': 5,
            'sha256': 'a' * 64, 'token': 'b' * 64,
          },
          'mobile.workspaceRecovery.trash' => {
            'workspaceId': payload['workspaceId'], 'relativePath': 'assets',
            'token': payload['expectedToken'], 'trashed': true,
            'item': {...item, 'copyBased': payload['allowCrossVolume'] == true,
              if (wrong) 'sha256': 'c' * 64},
          },
          'mobile.workspaceRecovery.list' => {
            'items': [{...item, if (pending) ...{
              'copyBased': true, 'sourceCleanupPending': true,
              'quarantineRelativePath': '.alera-mobile-recovery-${item['id']}.tmp',
            }}], 'limit': 64, 'capacityBytes': 1024 * 1024 * 1024,
          },
          'mobile.workspaceRecovery.restore' => {
            'workspaceId': payload['workspaceId'], 'trashId': item['id'],
            'relativePath': wrong ? 'other' : 'assets',
            'sha256': item['sha256'], 'restored': true,
          },
          _ => <String, Object?>{},
        };
        socket.add(jsonEncode({'id': command['id'], 'ok': true, 'payload': response}));
      });
    });
    addTearDown(subscription.cancel);
    final client = await MobileRuntimeClient.connect(
      'ws://${server.address.address}:${server.port}',
    );
    addTearDown(client.dispose);
    expect(client.supportsWorkspaceNativeTrash, isFalse);
    expect(client.supportsWorkspaceCrossVolumeTrash, isFalse);
    await client.authenticate(deviceId: 'phone', deviceToken: 'token');
    expect(client.supportsWorkspaceNativeTrash, isTrue);
    expect(client.supportsWorkspaceCrossVolumeTrash, isTrue);
    final review = await client.reviewWorkspaceNativeTrash(
      workspaceId: 'workspace-1', relativePath: 'assets', isDirectory: true,
    );
    expect(review.entryCount, 2);
    final moved = await client.moveWorkspaceNativeToTrash(review);
    expect(moved.isNative, isTrue);
    expect(moved.isDirectory, isTrue);
    expect(requests.last['payload'], {
      'workspaceId': 'workspace-1', 'relativePath': 'assets',
      'isDirectory': true, 'expectedToken': 'b' * 64, 'confirmed': true,
    });
    final list = await client.listWorkspaceNativeTrash('workspace-1');
    expect(list.items.single.id, moved.id);
    expect(await client.restoreWorkspaceNativeFromTrash(workspaceId: 'workspace-1', item: moved), 'assets');
    expect(requests.last['payload'], {
      'workspaceId': 'workspace-1', 'trashId': moved.id, 'relativePath': 'assets',
      'sha256': 'a' * 64, 'confirmed': true,
    });
    final copied = await client.moveWorkspaceNativeToTrash(review, allowCrossVolume: true);
    expect(copied.copyBased, isTrue);
    expect((requests.last['payload'] as Map)['allowCrossVolume'], isTrue);
    await expectLater(client.restoreWorkspaceNativeFromTrash(workspaceId: 'workspace-1', item: copied), throwsUnsupportedError);
    expect(await client.restoreWorkspaceNativeFromTrash(workspaceId: 'workspace-1', item: copied, allowCrossVolume: true), 'assets');
    expect((requests.last['payload'] as Map)['allowCrossVolume'], isTrue);
    pending = true;
    final pendingList = await client.listWorkspaceNativeTrash('workspace-1');
    expect(pendingList.items.single.sourceCleanupPending, isTrue);
    expect(pendingList.items.single.quarantineRelativePath, '.alera-mobile-recovery-${item['id']}.tmp');
    crossCapability = false;
    await client.authenticate(deviceId: 'phone', deviceToken: 'token');
    expect(client.supportsWorkspaceCrossVolumeTrash, isFalse);
    await expectLater(client.moveWorkspaceNativeToTrash(review, allowCrossVolume: true), throwsUnsupportedError);
    wrong = true;
    await expectLater(client.moveWorkspaceNativeToTrash(review), throwsStateError);
    await expectLater(client.restoreWorkspaceNativeFromTrash(workspaceId: 'workspace-1', item: moved), throwsStateError);
    expect(requests.any((request) => request['type'] == 'mobile.workspaceFile.read'), isFalse);
  });

  test(
    'mobile trash, listing and restore are workspace-scoped and gated',
    () async {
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
          final command = jsonDecode(raw as String) as Map<String, Object?>;
          requests.add(command);
          if (socket.readyState != WebSocket.open) return;
          final type = command['type'];
          final conflict =
              type == 'mobile.workspaceTrash.restore' &&
              (command['payload'] as Map?)?['trashId'] == 'occupied';
          final entry = <String, Object?>{
            'id': 'a75be2ce-aed0-4b95-90b6-7c81dd034e0b',
            'relativePath': 'docs/test.md',
            'sha256': 'abc',
            'sizeBytes': 3,
            'deletedAtMs': 1791674400000,
          };
          socket.add(
            jsonEncode(<String, Object?>{
              'id': command['id'],
              'ok': !conflict,
              if (conflict) ...<String, Object?>{
                'error': 'Destination already exists',
                'errorCode': 'mobile_workspace_trash_restore_conflict',
              } else
                'payload': switch (type) {
                  'mobile.hello' => <String, Object?>{
                    'runtimeCapabilities': <String>[
                      mobileWorkspaceTextTrashCapability,
                    ],
                  },
                  'mobile.workspaceFile.trash' => entry,
                  'mobile.workspaceTrash.list' => <String, Object?>{
                    'items': <Object?>[entry],
                    'limit': 64,
                    'capacityBytes': 16 * 1024 * 1024,
                  },
                  _ => <String, Object?>{'relativePath': 'docs/test.md'},
                },
            }),
          );
        });
      });
      addTearDown(subscription.cancel);
      final client = await MobileRuntimeClient.connect(
        'ws://${server.address.address}:${server.port}',
      );
      addTearDown(client.dispose);
      expect(client.supportsWorkspaceTextTrash, isFalse);
      await client.authenticate(deviceId: 'phone', deviceToken: 'token');
      expect(client.supportsWorkspaceTextTrash, isTrue);
      final moved = await client.moveWorkspaceTextToTrash(
        workspaceId: 'workspace-1',
        relativePath: 'docs/test.md',
        expectedSha256: 'abc',
      );
      expect(moved.relativePath, 'docs/test.md');
      expect(moved.sizeBytes, 3);
      final list = await client.listWorkspaceTextTrash('workspace-1');
      expect(list.items.single.id, moved.id);
      expect(list.limit, 64);
      expect(list.capacityBytes, 16 * 1024 * 1024);
      final restored = await client.restoreWorkspaceTextFromTrash(
        workspaceId: 'workspace-1',
        trashId: moved.id,
      );
      expect(restored, 'docs/test.md');
      expect(
        requests.singleWhere(
          (request) => request['type'] == 'mobile.workspaceFile.trash',
        )['payload'],
        <String, Object?>{
          'workspaceId': 'workspace-1',
          'relativePath': 'docs/test.md',
          'expectedSha256': 'abc',
        },
      );
      expect(
        requests.singleWhere(
          (request) => request['type'] == 'mobile.workspaceTrash.list',
        )['payload'],
        <String, Object?>{'workspaceId': 'workspace-1'},
      );
      expect(
        requests.singleWhere(
          (request) => request['type'] == 'mobile.workspaceTrash.restore',
        )['payload'],
        <String, Object?>{'workspaceId': 'workspace-1', 'trashId': moved.id},
      );
      await expectLater(
        client.restoreWorkspaceTextFromTrash(
          workspaceId: 'workspace-1',
          trashId: 'occupied',
        ),
        throwsA(
          isA<MobileRuntimeConflictException>().having(
            (error) => error.code,
            'conflict code',
            'mobile_workspace_trash_restore_conflict',
          ),
        ),
      );
    },
  );
}
