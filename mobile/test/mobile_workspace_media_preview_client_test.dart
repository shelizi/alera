import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  const video = MobileWorkspaceDirectoryEntry(
    name: 'clip.mp4', relativePath: 'assets/clip.mp4', isDirectory: false,
    sizeBytes: 64 * 1024 * 1024, modifiedAtMs: 12345,
  );
  const audio = MobileWorkspaceDirectoryEntry(
    name: 'sound.wav', relativePath: 'assets/sound.wav', isDirectory: false,
    sizeBytes: 512000, modifiedAtMs: 99,
  );
  Uint8List frameHeader(int width, int height) {
    final png = Uint8List(33);
    png.setAll(0, [137,80,78,71,13,10,26,10,0,0,0,13,73,72,68,82]);
    ByteData.sublistView(png)..setUint32(16, width)..setUint32(20, height);
    png[24] = 8;
    png[25] = 6;
    return png;
  }
  Map<String, Object?> receipt() => {
    'workspaceId': 'w', 'relativePath': video.relativePath,
    'sizeBytes': video.sizeBytes, 'modifiedAtMs': video.modifiedAtMs,
    'mimeType': 'video/mp4', 'durationMs': 63250, 'width': 1920, 'height': 1080,
    'videoCodec': 'h264', 'audioCodec': 'aac', 'sampleRate': 48000, 'channels': 2,
    'thumbnail': {
      'previewWidth': 192, 'previewHeight': 108, 'previewMimeType': 'image/png',
      'bytesBase64': base64Encode(frameHeader(192, 108)),
    },
  };
  Map<String, Object?> audioReceipt() => {
    'workspaceId': 'w', 'relativePath': audio.relativePath,
    'sizeBytes': audio.sizeBytes, 'modifiedAtMs': audio.modifiedAtMs,
    'mimeType': 'audio/wav', 'durationMs': 2000,
    'audioCodec': 'pcm_s16le', 'sampleRate': 48000, 'channels': 1,
  };

  test('video metadata and bounded thumbnail receipts verify exact listing identity', () {
    final result = MobileWorkspaceMediaReceipt.checked(receipt(), 'w', video, 192);
    expect(result.isVideo, isTrue);
    expect(result.durationMs, 63250);
    expect((result.width, result.height), (1920, 1080));
    expect(result.videoCodec, 'h264');
    expect(result.audioCodec, 'aac');
    expect(result.sampleRate, 48000);
    expect(result.channels, 2);
    expect(result.thumbnail!.bytes, frameHeader(192,108));
    expect(formatWorkspaceMediaDuration(result.durationMs!), '1:03');
    expect(formatWorkspaceMediaDuration(3723000), '1:02:03');
  });

  test('metadata-only responses are valid for audio and unavailable video frames', () {
    final sound = MobileWorkspaceMediaReceipt.checked(audioReceipt(), 'w', audio, 0);
    expect(sound.isVideo, isFalse);
    expect(sound.width, isNull);
    expect(sound.thumbnail, isNull);
    expect(sound.audioCodec, 'pcm_s16le');
    final frameUnavailable = receipt()..['thumbnail'] = null;
    expect(MobileWorkspaceMediaReceipt.checked(frameUnavailable, 'w', video, 192).thumbnail, isNull);
    expect(MobileWorkspaceMediaReceipt.checked(frameUnavailable, 'w', video, 0).durationMs, 63250);
  });

  test('malformed metadata, stale identities, and unbounded frames fail closed', () {
    for (final (key, bad) in <(String, Object?)>[
      ('workspaceId', 'other'), ('relativePath', 'other.mp4'), ('sizeBytes', 1),
      ('modifiedAtMs', null), ('modifiedAtMs', 12346), ('mimeType', 'image/png'),
      ('durationMs', -1), ('durationMs', maxHostMediaDurationMs + 1),
      ('durationMs', 1.5), ('width', null), ('width', 20000), ('height', 0),
      ('videoCodec', 'h264\ntext'), ('sampleRate', 999999), ('channels', 65),
    ]) {
      expect(() => MobileWorkspaceMediaReceipt.checked(receipt()..[key] = bad, 'w', video, 192),
          throwsFormatException, reason: key);
    }
    for (final (key, bad) in <(String, Object?)>[
      ('previewWidth', 193), ('previewHeight', 107), ('previewMimeType', 'image/jpeg'),
      ('bytesBase64', 'a' * (maxHostImageThumbnailBytes * 2)),
      ('bytesBase64', base64Encode(Uint8List(33))),
    ]) {
      final response = receipt();
      (response['thumbnail']! as Map<String, Object?>)[key] = bad;
      expect(() => MobileWorkspaceMediaReceipt.checked(response, 'w', video, 192),
          throwsFormatException, reason: key);
    }
    expect(() => MobileWorkspaceMediaReceipt.checked(receipt(), 'w', video, 0), throwsFormatException);
    expect(() => MobileWorkspaceMediaReceipt.checked(audioReceipt()..['width'] = 10, 'w', audio, 0),
        throwsFormatException);
    expect(() => MobileWorkspaceMediaReceipt.checked(audioReceipt()..['thumbnail'] = receipt()['thumbnail'],
        'w', audio, 0), throwsFormatException);
  });

  test('request admission rejects unsupported formats, paths, and sizes', () {
    expect(canRequestWorkspaceMediaPreview(video, 192), isTrue);
    expect(canRequestWorkspaceMediaPreview(video, 384), isTrue);
    expect(canRequestWorkspaceMediaPreview(audio, 0), isTrue);
    expect(canRequestWorkspaceMediaPreview(audio, 192), isFalse);
    expect(canRequestWorkspaceMediaPreview(video, 768), isFalse);
    for (final path in ['../clip.mp4', '/clip.mp4', 'C:/clip.mp4', '.git/clip.mp4',
      'assets//clip.mp4', 'assets/./clip.mp4', 'clip.mp4:secret', r'assets\clip.mp4',
      'clip.mp4.exe', 'mp4', 'assets/playlist.m3u8']) {
      final entry = MobileWorkspaceDirectoryEntry(name: 'clip.mp4', relativePath: path,
          isDirectory: false, sizeBytes: 100);
      expect(canRequestWorkspaceMediaPreview(entry, 192), isFalse, reason: path);
    }
    expect(canRequestWorkspaceMediaPreview(const MobileWorkspaceDirectoryEntry(
      name: 'clip.mp4', relativePath: 'clip.mp4', isDirectory: false,
      sizeBytes: maxHostMediaPreviewSourceBytes + 1,
    ), 192), isFalse);
  });

  test('authenticated RPC feature detection, exact payload, and legacy fallback', () async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final sockets = <WebSocket>[];
    final requests = <Map<String, Object?>>[];
    var modern = false;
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
                  if (modern) mobileWorkspaceMediaPreviewCapability]}
              : (message['payload'] as Map)['relativePath'] == audio.relativePath
                  ? audioReceipt() : receipt(),
        }));
      });
    });
    addTearDown(() async {
      for (final socket in sockets) { await socket.close(); }
      await subscription.cancel();
      await server.close(force: true);
    });
    Future<MobileRuntimeClient> connect() async {
      final client = await MobileRuntimeClient.connect('ws://${server.address.address}:${server.port}');
      addTearDown(client.dispose);
      await client.authenticate(deviceId: 'phone', deviceToken: 'token');
      return client;
    }
    final legacy = await connect();
    expect(legacy.supportsWorkspaceMediaPreview, isFalse);
    await expectLater(legacy.previewWorkspaceMedia(workspaceId: 'w', entry: video, maxEdge: 192),
        throwsUnsupportedError);
    expect(requests.where((r) => r['type'] == 'mobile.workspaceFile.mediaPreview'), isEmpty);
    modern = true;
    final client = await connect();
    expect(client.supportsWorkspaceMediaPreview, isTrue);
    final reply = await client.previewWorkspaceMedia(workspaceId: 'w', entry: video, maxEdge: 192);
    expect(reply.durationMs, 63250);
    expect(requests.last['type'], 'mobile.workspaceFile.mediaPreview');
    expect(requests.last['payload'], {
      'workspaceId': 'w', 'relativePath': video.relativePath, 'sizeBytes': video.sizeBytes,
      'modifiedAtMs': video.modifiedAtMs, 'maxEdge': 192,
    });
    final sound = await client.previewWorkspaceMedia(workspaceId: 'w', entry: audio, maxEdge: 0);
    expect(sound.audioCodec, 'pcm_s16le');
    final before = requests.length;
    await expectLater(client.previewWorkspaceMedia(workspaceId: 'w', entry: audio, maxEdge: 192),
        throwsArgumentError);
    expect(requests.length, before);
  });
}
