import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('folder view capability gates exact request, echo and filtered results', () async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final sockets = <WebSocket>[];
    final requests = <Map<String, Object?>>[];
    var modern = false;
    var wrongEcho = false;
    var wrongEntry = false;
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
        final hello = message['type'] == 'mobile.hello';
        socket.add(jsonEncode({
          'id': message['id'], 'ok': true,
          'payload': hello
              ? {'runtimeCapabilities': [
                    mobileWorkspaceDirectoryBrowseCapability,
                    if (modern) mobileWorkspaceDirectoryViewCapability,
                  ]}
              : {
                  'items': [
                    {
                      'name': wrongEntry ? 'no.txt' : 'picture.PNG',
                      'relativePath': wrongEntry ? 'src/no.txt' : 'src/picture.PNG',
                      'isDirectory': false,
                      'sizeBytes': 100,
                      'modifiedAtMs': 1234567,
                    },
                  ],
                  'hasMore': false,
                  'nextOffset': (payload?['offset'] as int? ?? 0) + 1,
                  if (payload?.containsKey('view') == true)
                    'view': wrongEcho ? const MobileWorkspaceDirectoryView().toJson() : payload!['view'],
                },
        }));
      });
    });
    addTearDown(subscription.cancel);
    Future<MobileRuntimeClient> connect() async {
      final client = await MobileRuntimeClient.connect(
        'ws://${server.address.address}:${server.port}',
      );
      addTearDown(client.dispose);
      await client.authenticate(deviceId: 'phone', deviceToken: 'token');
      return client;
    }

    const view = MobileWorkspaceDirectoryView(
      sort: MobileWorkspaceDirectorySort.modified,
      descending: true,
      foldersFirst: false,
      kind: MobileWorkspaceDirectoryKind.files,
      nameContains: 'pic',
      extension: 'png',
    );
    final legacy = await connect();
    expect(legacy.supportsWorkspaceDirectoryView, isFalse);
    await expectLater(legacy.listWorkspaceDirectory(workspaceId: 'w', view: view), throwsUnsupportedError);
    expect(requests.where((r) => r['type'] == 'mobile.workspaceDirectory.list'), isEmpty);
    await legacy.listWorkspaceDirectory(workspaceId: 'w');
    expect((requests.last['payload'] as Map).containsKey('view'), isFalse);
    modern = true;
    final client = await connect();
    expect(client.supportsWorkspaceDirectoryView, isTrue);
    final page = await client.listWorkspaceDirectory(
      workspaceId: 'w', relativePath: 'src', offset: 100, limit: 20,
      showHidden: true, view: view,
    );
    expect(page.items.single.modifiedAtMs, 1234567);
    expect(page.nextOffset, 101);
    expect(requests.last['payload'], {
      'workspaceId': 'w', 'relativePath': 'src', 'offset': 100, 'limit': 20,
      'showHidden': true,
      'view': {
        'sort': 'modified', 'descending': true, 'foldersFirst': false,
        'kind': 'files', 'nameContains': 'pic', 'extension': 'png',
      },
    });
    wrongEcho = true;
    await expectLater(client.listWorkspaceDirectory(workspaceId: 'w', view: view), throwsFormatException);
    wrongEcho = false;
    wrongEntry = true;
    await expectLater(client.listWorkspaceDirectory(workspaceId: 'w', view: view), throwsFormatException);
    final before = requests.length;
    await expectLater(client.listWorkspaceDirectory(
      workspaceId: 'w', view: const MobileWorkspaceDirectoryView(extension: '.png'),
    ), throwsArgumentError);
    expect(requests.length, before);
  });
}
