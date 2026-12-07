import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('folder copy validates source bytes, destination and confirmed receipt', () async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final sockets = <WebSocket>[];
    final requests = <Map<String, Object?>>[];
    var wrong = false;
    var wrongBytes = false;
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
          'mobile.hello' => {'runtimeCapabilities': [mobileWorkspaceDirectoryCopyCapability]},
          'mobile.workspaceDirectory.copySelect' => {
            'workspaceId': payload['workspaceId'], 'relativePath': payload['relativePath'],
            'destination': '', 'entryCount': 2, 'totalBytes': 256, 'token': 'c' * 64,
          },
          'mobile.workspaceDirectory.copyReview' => {
            'workspaceId': payload['workspaceId'], 'relativePath': payload['relativePath'],
            'destination': wrong ? 'wrong' : 'dest/folder',
            'entryCount': 2, 'totalBytes': wrongBytes ? 255 : 256, 'token': 'd' * 64,
          },
          'mobile.workspaceDirectory.copy' => {
            'workspaceId': payload['workspaceId'], 'relativePath': payload['relativePath'],
            'destination': wrong ? 'wrong' : 'dest/folder',
            'token': payload['expectedToken'], 'copied': true,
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
    expect(client.supportsWorkspaceDirectoryCopy, isFalse);
    await client.authenticate(deviceId: 'phone', deviceToken: 'token');
    expect(client.supportsWorkspaceDirectoryCopy, isTrue);
    final source = await client.selectWorkspaceDirectoryCopy(
      workspaceId: 'workspace-1', relativePath: 'src/folder',
    );
    expect(source.entryCount, 2);
    expect(source.totalBytes, 256);
    expect(source.destination, isEmpty);
    await expectLater(client.reviewWorkspaceDirectoryCopy(
      source: source, destinationDirectory: 'src/folder/child', newName: 'folder',
    ), throwsArgumentError);
    final review = await client.reviewWorkspaceDirectoryCopy(
      source: source, destinationDirectory: 'dest', newName: 'folder',
    );
    expect(requests.last['payload'], {
      'workspaceId': 'workspace-1', 'relativePath': 'src/folder',
      'destinationDirectory': 'dest', 'newName': 'folder', 'sourceToken': 'c' * 64,
    });
    expect(await client.copyWorkspaceDirectory(review), 'dest/folder');
    expect(requests.last['payload'], {
      'workspaceId': 'workspace-1', 'relativePath': 'src/folder',
      'destinationDirectory': 'dest', 'newName': 'folder',
      'expectedToken': 'd' * 64, 'confirmed': true,
    });
    wrongBytes = true;
    await expectLater(client.reviewWorkspaceDirectoryCopy(
      source: source, destinationDirectory: 'dest', newName: 'folder',
    ), throwsStateError);
    wrong = true;
    await expectLater(client.copyWorkspaceDirectory(review), throwsStateError);
    expect(requests.any((request) => request['type'] == 'mobile.workspaceFile.read'), isFalse);
  });

  test('folder relocation validates selected folder, exact target and confirmation receipt', () async {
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
    final subscription = server.listen((request) async {
      final socket = await WebSocketTransformer.upgrade(request);
      sockets.add(socket);
      socket.listen((raw) {
        final command = jsonDecode(raw as String) as Map<String, Object?>;
        requests.add(command);
        final payload = Map<String, Object?>.from(command['payload'] as Map);
        final response = switch (command['type']) {
          'mobile.hello' => {'runtimeCapabilities': [mobileWorkspaceDirectoryRelocateCapability]},
          'mobile.workspaceDirectory.relocateSelect' => {
            'workspaceId': payload['workspaceId'], 'relativePath': payload['relativePath'],
            'destination': '', 'entryCount': 2, 'token': 'e' * 64,
          },
          'mobile.workspaceDirectory.relocateReview' => {
            'workspaceId': payload['workspaceId'], 'relativePath': payload['relativePath'],
            'destination': wrong ? 'wrong' : 'dest/folder',
            'entryCount': 2, 'token': 'f' * 64,
          },
          'mobile.workspaceDirectory.relocate' => {
            'workspaceId': payload['workspaceId'], 'relativePath': payload['relativePath'],
            'destination': wrong ? 'wrong' : 'dest/folder',
            'token': payload['expectedToken'], 'relocated': true,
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
    expect(client.supportsWorkspaceDirectoryRelocate, isFalse);
    await client.authenticate(deviceId: 'phone', deviceToken: 'token');
    expect(client.supportsWorkspaceDirectoryRelocate, isTrue);
    final source = await client.selectWorkspaceDirectoryRelocation(
      workspaceId: 'workspace-1', relativePath: 'src/folder',
    );
    expect(source.entryCount, 2);
    expect(source.destination, isEmpty);
    await expectLater(client.reviewWorkspaceDirectoryRelocation(
      source: source, destinationDirectory: 'src/folder/child', newName: 'folder',
    ), throwsArgumentError);
    final review = await client.reviewWorkspaceDirectoryRelocation(
      source: source, destinationDirectory: 'dest', newName: 'folder',
    );
    expect(requests.last['payload'], {
      'workspaceId': 'workspace-1', 'relativePath': 'src/folder',
      'destinationDirectory': 'dest', 'newName': 'folder', 'sourceToken': 'e' * 64,
    });
    expect(await client.relocateWorkspaceDirectory(review), 'dest/folder');
    expect(requests.last['payload'], {
      'workspaceId': 'workspace-1', 'relativePath': 'src/folder',
      'destinationDirectory': 'dest', 'newName': 'folder',
      'expectedToken': 'f' * 64, 'confirmed': true,
    });
    wrong = true;
    await expectLater(client.relocateWorkspaceDirectory(review), throwsStateError);
    await expectLater(client.reviewWorkspaceDirectoryRelocation(
      source: source, destinationDirectory: 'dest', newName: 'folder',
    ), throwsStateError);
    expect(requests.any((request) => request['type'] == 'mobile.workspaceFile.read'), isFalse);
  });

  test('regular copy uses independent source and destination tokens and verifies receipt', () async {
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
    final subscription = server.listen((request) async {
      final socket = await WebSocketTransformer.upgrade(request);
      sockets.add(socket);
      socket.listen((raw) {
        final command = jsonDecode(raw as String) as Map<String, Object?>;
        requests.add(command);
        final payload = Map<String, Object?>.from(command['payload'] as Map);
        final response = switch (command['type']) {
          'mobile.hello' => {'runtimeCapabilities': [mobileWorkspaceRegularCopyCapability]},
          'mobile.workspaceFile.copySelect' => {
            'workspaceId': payload['workspaceId'], 'relativePath': payload['relativePath'],
            'sizeBytes': 5, 'token': 'c' * 64,
          },
          'mobile.workspaceFile.copyReview' => {
            'workspaceId': payload['workspaceId'], 'relativePath': payload['relativePath'],
            'destination': wrong ? 'wrong.bin' : 'photo copy.bin',
            'sizeBytes': 5, 'token': 'd' * 64,
          },
          'mobile.workspaceFile.copyRegular' => {
            'workspaceId': payload['workspaceId'], 'relativePath': payload['relativePath'],
            'destination': wrong ? 'wrong.bin' : 'photo copy.bin',
            'token': payload['expectedToken'], 'copied': true,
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
    expect(client.supportsWorkspaceRegularCopy, isFalse);
    await client.authenticate(deviceId: 'phone', deviceToken: 'token');
    expect(client.supportsWorkspaceRegularCopy, isTrue);
    final source = await client.selectWorkspaceRegularCopy(
      workspaceId: 'workspace-1', relativePath: 'photo.bin',
    );
    final review = await client.reviewWorkspaceRegularCopy(
      source: source, destinationDirectory: '', newName: 'photo copy.bin',
    );
    expect(requests.last['payload'], {
      'workspaceId': 'workspace-1', 'relativePath': 'photo.bin',
      'destinationDirectory': '', 'newName': 'photo copy.bin', 'sourceToken': 'c' * 64,
    });
    expect(await client.copyWorkspaceRegularFile(review), 'photo copy.bin');
    expect(requests.last['payload'], {
      'workspaceId': 'workspace-1', 'relativePath': 'photo.bin',
      'destinationDirectory': '', 'newName': 'photo copy.bin',
      'expectedToken': 'd' * 64, 'confirmed': true,
    });
    wrong = true;
    await expectLater(client.copyWorkspaceRegularFile(review), throwsStateError);
    await expectLater(client.reviewWorkspaceRegularCopy(
      source: source, destinationDirectory: '', newName: 'photo copy.bin',
    ), throwsStateError);
    expect(requests.any((request) => request['type'] == 'mobile.workspaceFile.read'), isFalse);
  });

  test('regular move uses source token, exact destination review and confirmed receipt', () async {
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
    final subscription = server.listen((request) async {
      final socket = await WebSocketTransformer.upgrade(request);
      sockets.add(socket);
      socket.listen((raw) {
        final command = jsonDecode(raw as String) as Map<String, Object?>;
        requests.add(command);
        final payload = Map<String, Object?>.from(command['payload'] as Map);
        final response = switch (command['type']) {
          'mobile.hello' => {
            'runtimeCapabilities': [mobileWorkspaceRegularMoveCapability],
          },
          'mobile.workspaceFile.moveSelect' => {
            'workspaceId': payload['workspaceId'],
            'relativePath': payload['relativePath'],
            'sizeBytes': 5,
            'token': 'a' * 64,
          },
          'mobile.workspaceFile.moveReview' => {
            'workspaceId': payload['workspaceId'],
            'relativePath': payload['relativePath'],
            'destination': wrong ? 'wrong.bin' : 'file.bin',
            'sizeBytes': 5,
            'token': 'b' * 64,
          },
          'mobile.workspaceFile.moveRegular' => {
            'workspaceId': payload['workspaceId'],
            'relativePath': payload['relativePath'],
            'destination': wrong ? 'wrong.bin' : 'file.bin',
            'token': payload['expectedToken'],
            'moved': true,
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
    expect(client.supportsWorkspaceRegularMove, isFalse);
    await client.authenticate(deviceId: 'phone', deviceToken: 'token');
    expect(client.supportsWorkspaceRegularMove, isTrue);
    final source = await client.selectWorkspaceRegularMove(
      workspaceId: 'workspace-1', relativePath: 'src/file.bin',
    );
    expect(source.token, 'a' * 64);
    final review = await client.reviewWorkspaceRegularMove(
      source: source, destinationDirectory: '',
    );
    expect(requests.last['payload'], {
      'workspaceId': 'workspace-1',
      'relativePath': 'src/file.bin',
      'destinationDirectory': '',
      'sourceToken': 'a' * 64,
    });
    expect(await client.moveWorkspaceRegularFile(review), 'file.bin');
    expect(requests.last['payload'], {
      'workspaceId': 'workspace-1',
      'relativePath': 'src/file.bin',
      'destinationDirectory': '',
      'expectedToken': 'b' * 64,
      'confirmed': true,
    });
    wrong = true;
    await expectLater(client.moveWorkspaceRegularFile(review), throwsStateError);
    await expectLater(client.reviewWorkspaceRegularMove(source: source, destinationDirectory: ''), throwsStateError);
    expect(requests.any((request) => request['type'] == 'mobile.workspaceFile.read'), isFalse);
  });

  test('regular rename negotiates capability and validates exact review and receipt', () async {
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
    final subscription = server.listen((request) async {
      final socket = await WebSocketTransformer.upgrade(request);
      sockets.add(socket);
      socket.listen((raw) {
        final command = jsonDecode(raw as String) as Map<String, Object?>;
        requests.add(command);
        final payload = Map<String, Object?>.from(command['payload'] as Map);
        final response = switch (command['type']) {
          'mobile.hello' => {
            'runtimeCapabilities': [mobileWorkspaceRegularRenameCapability],
          },
          'mobile.workspaceFile.renameReview' => {
            'workspaceId': payload['workspaceId'],
            'relativePath': payload['relativePath'],
            'destination': wrong ? 'wrong.bin' : 'src/new.bin',
            'sizeBytes': 5,
            'token': 'a' * 64,
          },
          'mobile.workspaceFile.renameRegular' => {
            'workspaceId': payload['workspaceId'],
            'relativePath': payload['relativePath'],
            'destination': wrong ? 'wrong.bin' : 'src/new.bin',
            'token': payload['expectedToken'],
            'renamed': true,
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
    expect(client.supportsWorkspaceRegularRename, isFalse);
    await client.authenticate(deviceId: 'phone', deviceToken: 'token');
    expect(client.supportsWorkspaceRegularRename, isTrue);
    final reviewed = await client.reviewWorkspaceRegularRename(
      workspaceId: 'workspace-1', relativePath: 'src/old.bin', newName: 'new.bin',
    );
    expect(reviewed.sizeBytes, 5);
    expect(await client.renameWorkspaceRegularFile(reviewed), 'src/new.bin');
    expect(requests.last['payload'], {
      'workspaceId': 'workspace-1',
      'relativePath': 'src/old.bin',
      'newName': 'new.bin',
      'expectedToken': 'a' * 64,
      'confirmed': true,
    });
    wrong = true;
    await expectLater(client.renameWorkspaceRegularFile(reviewed), throwsStateError);
    await expectLater(
      client.reviewWorkspaceRegularRename(workspaceId: 'workspace-1',
        relativePath: 'src/old.bin', newName: 'new.bin'),
      throwsStateError,
    );
    expect(requests.any((request) => request['type'] == 'mobile.workspaceFile.read'), isFalse);
  });

  test('mobile rename uses selected workspace and expected SHA without overwrite flag', () async {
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
        final conflicting =
            command['type'] == 'mobile.workspaceFile.rename' &&
            (command['payload'] as Map?)?['newName'] == 'exists.md';
        socket.add(
          jsonEncode(<String, Object?>{
            'id': command['id'],
            'ok': !conflicting,
            if (conflicting) ...<String, Object?>{
              'error': 'Destination exists',
              'errorCode': 'mobile_workspace_file_rename_conflict',
            } else
              'payload': command['type'] == 'mobile.hello'
                  ? <String, Object?>{
                      'runtimeCapabilities': <String>[
                        mobileWorkspaceTextRenameCapability,
                      ],
                    }
                  : <String, Object?>{'relativePath': 'src/renamed.md'},
          }),
        );
      });
    });
    addTearDown(subscription.cancel);
    final client = await MobileRuntimeClient.connect(
      'ws://${server.address.address}:${server.port}',
    );
    addTearDown(client.dispose);
    expect(client.supportsWorkspaceTextRename, isFalse);
    await client.authenticate(deviceId: 'phone', deviceToken: 'token');
    expect(client.supportsWorkspaceTextRename, isTrue);
    final renamed = await client.renameWorkspaceText(
      workspaceId: 'workspace-1',
      relativePath: 'src/notes.md',
      newName: 'renamed.md',
      expectedSha256: 'sha256-expected',
    );
    expect(renamed, 'src/renamed.md');
    expect(
      requests.singleWhere(
        (request) => request['type'] == 'mobile.workspaceFile.rename',
      )['payload'],
      <String, Object?>{
        'workspaceId': 'workspace-1',
        'relativePath': 'src/notes.md',
        'newName': 'renamed.md',
        'expectedSha256': 'sha256-expected',
      },
    );
    await expectLater(
      client.renameWorkspaceText(
        workspaceId: 'workspace-1',
        relativePath: 'src/notes.md',
        newName: 'exists.md',
        expectedSha256: 'sha256-expected',
      ),
      throwsA(
        isA<MobileRuntimeConflictException>().having(
          (error) => error.code,
          'code',
          'mobile_workspace_file_rename_conflict',
        ),
      ),
    );
  });
}
