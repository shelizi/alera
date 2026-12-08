import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';

const source = MobileWorkspaceDirectoryEntry(
  name: 'sample.zip',
  relativePath: 'assets/sample.zip',
  isDirectory: false,
  sizeBytes: 512,
);
final digest = 'a' * 64;
final token = 'b' * 64;
Map<String, Object?> inventoryJson() => {
  'relativePath': source.relativePath,
  'sizeBytes': source.sizeBytes,
  'sha256': digest,
  'expandedBytes': 3,
  'entries': [
    {'relativePath': '資料', 'isDirectory': true, 'sizeBytes': 0},
    {'relativePath': '資料/data.bin', 'isDirectory': false, 'sizeBytes': 3},
    {'relativePath': 'empty', 'isDirectory': true, 'sizeBytes': 0},
  ],
};
Map<String, Object?> reviewJson(String directory, String name) => {
  'workspaceId': 'ws',
  'relativePath': source.relativePath,
  'sizeBytes': source.sizeBytes,
  'sourceSha256': digest,
  'destination': directory.isEmpty ? name : '$directory/$name',
  'entryCount': 3,
  'expandedBytes': 3,
  'token': token,
};

class _Host {
  late HttpServer server;
  final sockets = <WebSocket>[];
  MobileRuntimeClient? client;
  final calls = <(String, Map<String, Object?>)>[];
  bool supported = true;
  String? wrong;
  bool closing = false;
  Future<void> open() async {
    server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    server.listen((request) async {
      final socket = await WebSocketTransformer.upgrade(request);
      sockets.add(socket);
      socket.listen((raw) {
        if (closing) return;
        final message = jsonDecode(raw as String) as Map<String, Object?>;
        final type = message['type'] as String;
        final payload = (message['payload'] as Map? ?? {})
            .cast<String, Object?>();
        calls.add((type, payload));
        Map<String, Object?> response = {};
        switch (type) {
          case 'mobile.hello':
            response = {
              'runtimeCapabilities': [
                if (supported) mobileWorkspaceZipCapability,
              ],
            };
          case 'mobile.workspaceZip.inspect':
            response = {
              'workspaceId': wrong == 'scope' ? 'other' : 'ws',
              'inventory': inventoryJson(),
            };
          case 'mobile.workspaceZip.review':
          case 'mobile.workspaceZip.extract':
            response = reviewJson(
              payload['destinationDirectory'] as String,
              payload['newName'] as String,
            );
            if (type.endsWith('.extract')) response['extracted'] = true;
            if (wrong == 'destination') response['destination'] = 'elsewhere';
            if (wrong == 'extract' && type.endsWith('.extract')) {
              response['token'] = 'c' * 64;
            }
        }
        if (message['id'] != null && socket.readyState == WebSocket.open) {
          socket.add(
            jsonEncode({'id': message['id'], 'ok': true, 'payload': response}),
          );
        }
      });
    });
  }

  Future<MobileRuntimeClient> connect() async {
    final connected = await MobileRuntimeClient.connect(
      'ws://${server.address.address}:${server.port}',
    );
    await connected.authenticate(deviceId: 'phone', deviceToken: 'token');
    client = connected;
    return connected;
  }

  Future<void> close() async {
    closing = true;
    await client?.dispose();
    for (final socket in sockets) {
      await socket.close();
    }
    await server.close(force: true);
  }
}

void main() {
  test(
    'inventory validates paths, exact totals, empty folders, and parent case',
    () {
      final value = WorkspaceZipInventory.parse(inventoryJson(), source);
      expect(value.fileCount, 1);
      expect(value.folderCount, 2);
      expect(value.expandedBytes, 3);
      expect(workspaceZipDestination('target', 'new', value), 'target/new');
      expect(workspaceZipDestination('target', '../bad', value), isNull);
      expect(workspaceZipDestination('../outside', 'new', value), isNull);
      for (final path in [
        '../out',
        '/absolute',
        'C:/out',
        '.git/config',
        'a\\b',
        '資料/../x',
        'CON.txt',
        'other/data.bin',
        '資料',
      ]) {
        final raw = inventoryJson();
        final list = raw['entries'] as List<Map<String, Object?>>;
        list[1]['relativePath'] = path;
        expect(
          () => WorkspaceZipInventory.parse(raw, source),
          throwsFormatException,
          reason: path,
        );
      }
      final wrong = inventoryJson()..['expandedBytes'] = 4;
      expect(
        () => WorkspaceZipInventory.parse(wrong, source),
        throwsFormatException,
      );
      final long = inventoryJson()
        ..['entries'] = List.generate(
          1025,
          (i) => {'relativePath': 'f$i', 'isDirectory': false, 'sizeBytes': 0},
        );
      expect(
        () => WorkspaceZipInventory.parse(long, source),
        throwsFormatException,
      );
    },
  );

  test('authenticated RPC inspect review and extract are separate and verify exact token', () async {
    final host = _Host();
    await host.open();
    addTearDown(host.close);
    final client = await host.connect();
    final inventory = await client.inspectWorkspaceZip(
      workspaceId: 'ws',
      entry: source,
    );
    expect(host.calls.last.$1, 'mobile.workspaceZip.inspect');
    expect(host.calls.last.$2, {
      'workspaceId': 'ws',
      'relativePath': source.relativePath,
      'sizeBytes': source.sizeBytes,
    });
    final reviewed = await client.reviewWorkspaceZipDestination(
      workspaceId: 'ws',
      inventory: inventory,
      directory: 'target',
      name: 'new',
    );
    expect(host.calls.last.$1, 'mobile.workspaceZip.review');
    expect(host.calls.last.$2['sourceSha256'], digest);
    expect(host.calls.where((c) => c.$1.endsWith('.extract')), isEmpty);
    expect(await client.extractWorkspaceZip(review: reviewed), 'target/new');
    expect(host.calls.last.$1, 'mobile.workspaceZip.extract');
    expect(host.calls.last.$2['confirmed'], true);
    expect(host.calls.last.$2['expectedToken'], token);
    host.wrong = 'extract';
    await expectLater(
      client.extractWorkspaceZip(review: reviewed),
      throwsFormatException,
    );
    expect(host.calls.where((c) => c.$1.endsWith('.extract')).length, 2);
  });

  test('wrong workspace or destination responses fail closed', () async {
    final host = _Host();
    await host.open();
    addTearDown(host.close);
    final client = await host.connect();
    host.wrong = 'scope';
    await expectLater(
      client.inspectWorkspaceZip(workspaceId: 'ws', entry: source),
      throwsFormatException,
    );
    host.wrong = null;
    final inventory = await client.inspectWorkspaceZip(
      workspaceId: 'ws',
      entry: source,
    );
    host.wrong = 'destination';
    await expectLater(
      client.reviewWorkspaceZipDestination(
        workspaceId: 'ws',
        inventory: inventory,
        directory: '',
        name: 'out',
      ),
      throwsFormatException,
    );
    expect(host.calls.where((c) => c.$1.endsWith('.extract')), isEmpty);
  });

  test('older Host does not issue unsupported RPCs', () async {
    final host = _Host()..supported = false;
    await host.open();
    addTearDown(host.close);
    final client = await host.connect();
    expect(client.supportsWorkspaceZip, isFalse);
    await expectLater(
      client.inspectWorkspaceZip(workspaceId: 'ws', entry: source),
      throwsUnsupportedError,
    );
    expect(
      host.calls.where((c) => c.$1.startsWith('mobile.workspaceZip.')),
      isEmpty,
    );
  });
}
