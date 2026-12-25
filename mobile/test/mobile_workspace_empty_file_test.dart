import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';
import 'package:crypto/crypto.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('an empty file can be read and edited', () async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    addTearDown(() => server.close(force: true));
    final subscription = server.listen((request) async {
      final socket = await WebSocketTransformer.upgrade(request);
      addTearDown(socket.close);
      socket.listen((raw) {
        final command = jsonDecode(raw as String) as Map<String, Object?>;
        socket.add(
          jsonEncode({
            'id': command['id'],
            'ok': true,
            'payload': command['type'] == 'mobile.workspaceFile.read'
                ? {
                    'relativePath': 'empty.txt',
                    'offset': 0,
                    'nextOffset': 0,
                    'totalBytes': 0,
                    'mimeType': 'text/plain',
                    'isText': true,
                    'dataBase64': '',
                  }
                : {
                    'runtimeCapabilities': [
                      mobileWorkspaceDirectoryBrowseCapability,
                      mobileCodexWorkspaceFilesCapability,
                    ],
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
    await client.authenticate(deviceId: 'phone', deviceToken: 'token');
    final preview = await loadWorkspaceTextPreview(
      (offset, length) => client.readWorkspaceFile(
        workspaceId: 'workspace',
        relativePath: 'empty.txt',
        offset: offset,
        length: length,
      ),
    );
    expect(preview.text, isEmpty);
    expect(preview.originalSha256, sha256.convert(const []).toString());
  });
}
