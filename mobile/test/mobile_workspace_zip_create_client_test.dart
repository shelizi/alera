import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';

final token = 'a' * 64;
final digest = 'b' * 64;

WorkspaceZipCreateSelection selection({bool hidden = false}) =>
    WorkspaceZipCreateSelection(
      directory: 'source',
      showHidden: hidden,
      roots: const [
        MobileWorkspaceDirectoryEntry(
          name: 'assets',
          relativePath: 'source/assets',
          isDirectory: true,
          sizeBytes: 0,
        ),
        MobileWorkspaceDirectoryEntry(
          name: 'note.txt',
          relativePath: 'source/note.txt',
          isDirectory: false,
          sizeBytes: 2,
        ),
      ],
    );

Map<String, Object?> reviewJson(
  WorkspaceZipCreateSelection selected,
  String directory,
  String name,
) => {
  'workspaceId': 'ws',
  'sourceDirectory': selected.directory,
  'roots': selected.requestRoots,
  'showHidden': selected.showHidden,
  'destination': directory.isEmpty ? name : '$directory/$name',
  'entries': <Map<String, Object?>>[
    {'relativePath': 'assets', 'isDirectory': true, 'sizeBytes': 0},
    {'relativePath': 'assets/資料.bin', 'isDirectory': false, 'sizeBytes': 3},
    {'relativePath': 'assets/empty', 'isDirectory': true, 'sizeBytes': 0},
    {'relativePath': 'note.txt', 'isDirectory': false, 'sizeBytes': 2},
  ],
  'entryCount': 4,
  'expandedBytes': 5,
  'token': token,
};

Map<String, Object?> receiptJson(
  WorkspaceZipCreateSelection selected,
  String directory,
  String name,
) => reviewJson(selected, directory, name)
  ..remove('entries')
  ..addAll({'created': true, 'sizeBytes': 246, 'sha256': digest});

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
                mobileWorkspaceZipCapability,
                if (supported) mobileWorkspaceZipCreateCapability,
              ],
            };
          case 'mobile.workspaceZip.createReview':
            response = reviewJson(
              selection(),
              payload['destinationDirectory'] as String,
              payload['newName'] as String,
            );
            if (wrong == 'scope') response['sourceDirectory'] = 'elsewhere';
            if (wrong == 'root') {
              response['roots'] = [
                {'name': 'assets', 'isDirectory': true, 'sizeBytes': 0},
              ];
            }
          case 'mobile.workspaceZip.create':
            response = receiptJson(
              selection(),
              payload['destinationDirectory'] as String,
              payload['newName'] as String,
            );
            if (wrong == 'receipt') response['token'] = 'c' * 64;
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
    final value = await MobileRuntimeClient.connect(
      'ws://${server.address.address}:${server.port}',
    );
    await value.authenticate(deviceId: 'phone', deviceToken: 'token');
    client = value;
    return value;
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
    'selection limits and destination cannot be inside a selected folder',
    () {
      final selected = selection();
      expect(selected.suggestedName, 'workspace-selection.zip');
      expect(selected.destination('source', 'new.zip'), 'source/new.zip');
      expect(selected.destination('source/assets', 'new.zip'), isNull);
      expect(selected.destination('SOURCE/ASSETS/child', 'new.zip'), isNull);
      expect(selected.destination('../bad', 'new.zip'), isNull);
      expect(selected.destination('source', 'file.txt'), isNull);
      expect(
        canCreateWorkspaceZipSelection('source', [
          selected.roots[0],
          selected.roots[0],
        ], false),
        isFalse,
      );
      expect(
        canCreateWorkspaceZipSelection(
          'source',
          List.generate(
            51,
            (i) => MobileWorkspaceDirectoryEntry(
              name: 'f$i',
              relativePath: 'source/f$i',
              isDirectory: false,
              sizeBytes: 0,
            ),
          ),
          false,
        ),
        isFalse,
      );
    },
  );

  test('inventory rejects injected roots, wrong root sizes, hidden entries and unsafe paths', () {
    final selected = selection();
    WorkspaceZipCreateReview parse(Map<String, Object?> data) =>
        WorkspaceZipCreateReview.parse(
          data,
          'ws',
          selected,
          'target',
          'new.zip',
        );
    final review = parse(reviewJson(selected, 'target', 'new.zip'));
    expect(review.fileCount, 2);
    expect(review.folderCount, 2);
    expect(review.expandedBytes, 5);
    for (final path in [
      'outside/file',
      '../escape',
      'assets/.secret',
      'assets/../bad',
      'assets/empty/../../bad',
      'note.txt/child',
      'assets/CON.txt',
      'assets/empty',
    ]) {
      final raw = reviewJson(selected, 'target', 'new.zip');
      final entries = raw['entries'] as List<Map<String, Object?>>;
      entries[1]['relativePath'] = path;
      expect(() => parse(raw), throwsFormatException, reason: path);
    }
    final wrong = reviewJson(selected, 'target', 'new.zip');
    final entries = wrong['entries'] as List<Map<String, Object?>>;
    entries.last['sizeBytes'] = 3;
    wrong['expandedBytes'] = 6;
    expect(() => parse(wrong), throwsFormatException);
    final missing = reviewJson(selected, 'target', 'new.zip');
    (missing['entries'] as List).removeLast();
    missing['entryCount'] = 3;
    missing['expandedBytes'] = 3;
    expect(() => parse(missing), throwsFormatException);
    expect(
      () => review.verifyCreation(
        receiptJson(selected, 'target', 'new.zip')..['sha256'] = 'bad',
      ),
      throwsFormatException,
    );
  });

  test('authenticated review and creation use separate consent and exact selected roots', () async {
    final host = _Host();
    await host.open();
    addTearDown(host.close);
    final client = await host.connect();
    expect(client.supportsWorkspaceZipCreate, isTrue);
    final selected = selection();
    final review = await client.reviewWorkspaceZipCreate(
      workspaceId: 'ws',
      selection: selected,
      directory: 'target',
      name: 'new.zip',
    );
    expect(host.calls.last.$1, 'mobile.workspaceZip.createReview');
    expect(host.calls.last.$2, {
      'workspaceId': 'ws',
      'sourceDirectory': 'source',
      'roots': selected.requestRoots,
      'showHidden': false,
      'destinationDirectory': 'target',
      'newName': 'new.zip',
    });
    expect(
      host.calls.where((call) => call.$1 == 'mobile.workspaceZip.create'),
      isEmpty,
    );
    final result = await client.createWorkspaceZip(review: review);
    expect(result.destination, 'target/new.zip');
    expect(result.sizeBytes, 246);
    expect(result.sha256, digest);
    expect(host.calls.last.$2['expectedToken'], token);
    expect(host.calls.last.$2['confirmed'], true);
    host.wrong = 'receipt';
    await expectLater(
      client.createWorkspaceZip(review: review),
      throwsFormatException,
    );
    expect(
      host.calls
          .where((call) => call.$1 == 'mobile.workspaceZip.create')
          .length,
      2,
    );
  });

  test('wrong scope or root list is rejected and old extraction-only Host does not create', () async {
    final host = _Host();
    await host.open();
    addTearDown(host.close);
    final client = await host.connect();
    for (final wrong in ['scope', 'root']) {
      host.wrong = wrong;
      await expectLater(
        client.reviewWorkspaceZipCreate(
          workspaceId: 'ws',
          selection: selection(),
          directory: 'target',
          name: 'new.zip',
        ),
        throwsFormatException,
      );
    }
    expect(
      host.calls.where((call) => call.$1 == 'mobile.workspaceZip.create'),
      isEmpty,
    );
    final legacy = _Host()..supported = false;
    await legacy.open();
    addTearDown(legacy.close);
    final old = await legacy.connect();
    expect(old.supportsWorkspaceZip, isTrue);
    expect(old.supportsWorkspaceZipCreate, isFalse);
    await expectLater(
      old.reviewWorkspaceZipCreate(
        workspaceId: 'ws',
        selection: selection(),
        directory: 'target',
        name: 'new.zip',
      ),
      throwsArgumentError,
    );
    expect(
      legacy.calls.where(
        (call) => call.$1.startsWith('mobile.workspaceZip.create'),
      ),
      isEmpty,
    );
  });
}
