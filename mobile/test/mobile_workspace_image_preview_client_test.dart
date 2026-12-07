import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('large image capability validates exact authenticated RPC and rejects changed receipts', () async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final sockets = <WebSocket>[];
    final requests = <Map<String, Object?>>[];
    var modern = false;
    const entry = MobileWorkspaceDirectoryEntry(name: 'photo.jpg',
        relativePath: 'src/photo.jpg', isDirectory: false,
        sizeBytes: 12 * 1024 * 1024, modifiedAtMs: 12345);
    // The client protocol checks the header before decoding. Actual raster
    // decoding is covered by the core and widget tests.
    final png = Uint8List(33);
    png.setAll(0, [137,80,78,71,13,10,26,10,0,0,0,13,73,72,68,82]);
    ByteData.sublistView(png)..setUint32(16, 192)..setUint32(20, 96);
    png[24] = 8;
    png[25] = 6;
    final reply = <String, Object?>{
      'workspaceId': 'w', 'relativePath': entry.relativePath,
      'sizeBytes': entry.sizeBytes, 'modifiedAtMs': entry.modifiedAtMs,
      'width': 6000, 'height': 3000, 'previewWidth': 192, 'previewHeight': 96,
      'mimeType': 'image/jpeg', 'previewMimeType': 'image/png',
      'bytesBase64': base64Encode(png),
    };
    final subscription = server.listen((request) async {
      final socket = await WebSocketTransformer.upgrade(request);
      sockets.add(socket);
      socket.listen((raw) {
        final message = jsonDecode(raw as String) as Map<String, Object?>;
        requests.add(message);
        socket.add(jsonEncode({
          'id': message['id'], 'ok': true,
          'payload': message['type'] == 'mobile.hello'
              ? {'runtimeCapabilities': [mobileWorkspaceDirectoryBrowseCapability,
                  if (modern) mobileWorkspaceImagePreviewCapability]}
              : reply,
        }));
      });
    });
    addTearDown(() async {
      for (final socket in sockets) { await socket.close(); }
      await subscription.cancel();
      await server.close(force: true);
    });
    Future<MobileRuntimeClient> connect() async {
      final client = await MobileRuntimeClient.connect(
          'ws://${server.address.address}:${server.port}');
      addTearDown(client.dispose);
      await client.authenticate(deviceId: 'phone', deviceToken: 'token');
      return client;
    }
    final legacy = await connect();
    expect(legacy.supportsWorkspaceImagePreview, isFalse);
    await expectLater(legacy.previewWorkspaceImage(workspaceId: 'w', entry: entry, maxEdge: 192),
        throwsUnsupportedError);
    expect(requests.where((r) => r['type'] == 'mobile.workspaceFile.imagePreview'), isEmpty);
    modern = true;
    final client = await connect();
    expect(client.supportsWorkspaceImagePreview, isTrue);
    Future<MobileWorkspaceImageReceipt> read() =>
        client.previewWorkspaceImage(workspaceId: 'w', entry: entry, maxEdge: 192);
    final response = await read();
    expect(response.width, 6000);
    expect(response.previewWidth, 192);
    expect(response.bytes, png);
    expect(requests.last['type'], 'mobile.workspaceFile.imagePreview');
    expect(requests.last['payload'], {
      'workspaceId': 'w', 'relativePath': entry.relativePath,
      'sizeBytes': entry.sizeBytes, 'modifiedAtMs': entry.modifiedAtMs, 'maxEdge': 192,
    });
    for (final (key, value) in <(String, Object?)>[
      ('workspaceId', 'other'), ('relativePath', 'other.jpg'), ('sizeBytes', 1),
      ('modifiedAtMs', 12346), ('mimeType', 'image/png'), ('previewMimeType', 'image/jpeg'),
      ('width', 20000), ('height', 10000), ('previewWidth', 193), ('previewHeight', 95),
      ('bytesBase64', 'a' * (maxHostImageThumbnailBytes * 2)),
    ]) {
      final original = reply[key];
      reply[key] = value;
      await expectLater(read(), throwsFormatException, reason: key);
      reply[key] = original;
    }
    final before = requests.length;
    await expectLater(client.previewWorkspaceImage(workspaceId: 'w', entry: entry, maxEdge: 200),
        throwsArgumentError);
    expect(requests.length, before);
  });
}
