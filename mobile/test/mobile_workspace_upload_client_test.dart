import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:crypto/crypto.dart';
import 'package:flutter_test/flutter_test.dart';

const _chunk = mobileWorkspaceUploadChunkBytes;
final _id = 'a' * 32;
final _token = 'b' * 64;

class _Host {
  late HttpServer server;
  final sockets = <WebSocket>[];
  final clients = <MobileRuntimeClient>[];
  bool closing = false;
  final calls = <(String, Map<String, Object?>)>[];
  final bytes = <int>[];
  bool supported = true;
  String? wrong;
  void Function()? onChunk;
  String _path = '';
  int _size = 0;
  int completeCount = 0;
  int cancelCount = 0;

  Future<void> open() async {
    server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    server.listen((request) async {
      final socket = await WebSocketTransformer.upgrade(request);
      sockets.add(socket);
      socket.listen((raw) {
        if (closing) return;
        final message = jsonDecode(raw as String) as Map<String, Object?>;
        final type = message['type']! as String;
        final payload = (message['payload'] as Map? ?? {})
            .cast<String, Object?>();
        calls.add((type, payload));
        Map<String, Object?> response = {};
        switch (type) {
          case 'mobile.hello':
            response = {
              'runtimeCapabilities': [
                if (supported) mobileWorkspaceUploadCapability,
              ],
            };
          case 'mobile.workspaceUpload.review':
          case 'mobile.workspaceUpload.start':
            final directory = payload['relativeDirectory'] as String;
            final name = payload['name'] as String;
            _path = directory.isEmpty ? name : '$directory/$name';
            _size = payload['sizeBytes'] as int;
            response = {
              'workspaceId': 'ws',
              'relativePath': _path,
              'sizeBytes': _size,
              'token': _token,
              'chunkBytes': _chunk,
              'maxFileBytes': maxMobileWorkspaceUploadBytes,
              if (type.endsWith('.start')) 'uploadId': _id,
            };
            if (wrong == 'review' && type.endsWith('.review')) {
              response['relativePath'] = 'other.bin';
            }
            if (wrong == 'start' && type.endsWith('.start')) {
              response['token'] = 'c' * 64;
            }
          case 'mobile.workspaceUpload.chunk':
            final offset = payload['offset'] as int;
            expect(offset, bytes.length);
            final chunk = base64Decode(payload['dataBase64'] as String);
            expect(chunk.length, inInclusiveRange(1, _chunk));
            bytes.addAll(chunk);
            onChunk?.call();
            response = {
              'uploadId': _id,
              'nextOffset': bytes.length + (wrong == 'offset' ? 1 : 0),
            };
          case 'mobile.workspaceUpload.complete':
            completeCount++;
            expect(payload['sha256'], sha256.convert(bytes).toString());
            expect(bytes.length, _size);
            response = {
              'uploadId': _id,
              'workspaceId': 'ws',
              'relativePath': _path,
              'sizeBytes': _size,
              'sha256': payload['sha256'],
              'created': true,
            };
            if (wrong == 'complete') response['sha256'] = '0' * 64;
          case 'mobile.workspaceUpload.cancel':
            cancelCount++;
            response = {'uploadId': _id};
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
    final client = await MobileRuntimeClient.connect(
      'ws://${server.address.address}:${server.port}',
    );
    await client.authenticate(deviceId: 'phone', deviceToken: 'token');
    clients.add(client);
    return client;
  }

  Future<void> close() async {
    closing = true;
    for (final client in clients) {
      await client.dispose();
    }
    for (final socket in sockets) {
      await socket.close();
    }
    await server.close(force: true);
  }
}

Future<MobileWorkspaceUploadReview> review(
  MobileRuntimeClient client,
  int size,
) => client.reviewWorkspaceUpload(
  workspaceId: 'ws',
  relativeDirectory: 'assets',
  name: '測試.bin',
  sizeBytes: size,
);

void main() {
  late _Host host;
  late MobileRuntimeClient client;
  setUp(() async {
    host = _Host();
    await host.open();
    addTearDown(host.close);
    client = await host.connect();
  });

  test('review and exact confirmed upload stream bounded chunks and verify SHA-256', () async {
    final bytes = List.generate(_chunk * 2 + 17, (i) => i % 251);
    final plan = await review(client, bytes.length);
    expect(host.calls.last.$1, 'mobile.workspaceUpload.review');
    expect(host.calls.last.$2, {
        'workspaceId': 'ws',
        'relativeDirectory': 'assets',
        'name': '測試.bin',
        'sizeBytes': bytes.length,
    });
    expect(host.bytes, isEmpty);
    final progress = <int>[];
    var committing = 0;
    final result = await client.uploadWorkspaceFile(
      review: plan,
      isCurrent: () => true,
      openRead: () async* {
        yield bytes.sublist(0, 17);
        yield bytes.sublist(17, _chunk + 10);
        yield bytes.sublist(_chunk + 10);
      },
      onProgress: (received, total) {
        expect(total, bytes.length);
        progress.add(received);
      },
      onCommitting: () => committing++,
    );
    expect(result.relativePath, 'assets/測試.bin');
    expect(result.sha256, sha256.convert(bytes).toString());
    expect(host.bytes, bytes);
    expect(progress, [_chunk, _chunk * 2, bytes.length]);
    expect(committing, 1);
    expect(host.completeCount, 1);
    expect(host.cancelCount, 0);
    final start = host.calls
        .firstWhere((call) => call.$1.endsWith('.start'))
        .$2;
    expect(start['confirmed'], true);
    expect(start['expectedToken'], _token);
    expect(start['relativeDirectory'], 'assets');
  });

  test(
    'empty file requires start and digest-confirmed completion but no chunks',
    () async {
      final plan = await review(client, 0);
      final result = await client.uploadWorkspaceFile(
        review: plan,
        isCurrent: () => true,
        openRead: () => const Stream<List<int>>.empty(),
      );
      expect(host.bytes, isEmpty);
      expect(host.calls.where((call) => call.$1.endsWith('.chunk')), isEmpty);
      expect(result.sizeBytes, 0);
      expect(result.sha256, sha256.convert([]).toString());
      expect(host.completeCount, 1);
    },
  );

  test(
    'legacy Host does not send upload RPCs and oversize never reviews',
    () async {
      host.supported = false;
      final legacy = await host.connect();
      expect(legacy.supportsWorkspaceUpload, isFalse);
      await expectLater(review(legacy, 1), throwsUnsupportedError);
      await expectLater(
        review(client, maxMobileWorkspaceUploadBytes + 1),
        throwsArgumentError,
      );
      expect(
        host.calls.where(
          (call) => call.$1.startsWith('mobile.workspaceUpload.'),
        ),
        isEmpty,
      );
    },
  );

  test('wrong reviewed destination and start token fail closed', () async {
    host.wrong = 'review';
    await expectLater(review(client, 1), throwsFormatException);
    host.wrong = null;
    final plan = await review(client, 1);
    host.wrong = 'start';
    await expectLater(
      client.uploadWorkspaceFile(
        review: plan,
        isCurrent: () => true,
        openRead: () async* {
          fail('Should not read local data');
        },
      ),
      throwsFormatException,
    );
    expect(host.cancelCount, 1);
    expect(host.bytes, isEmpty);
    expect(host.completeCount, 0);
  });

  test('wrong offset cancels and never commits', () async {
    final plan = await review(client, 3);
    host.wrong = 'offset';
    await expectLater(
      client.uploadWorkspaceFile(
        review: plan,
        isCurrent: () => true,
        openRead: () async* {
          yield [0, 255, 128];
        },
      ),
      throwsFormatException,
    );
    expect(host.cancelCount, 1);
    expect(host.completeCount, 0);
  });

  test('cancellation during ack and before start fences completion', () async {
    final plan = await review(client, _chunk + 1);
    var current = false;
    await expectLater(
      client.uploadWorkspaceFile(
        review: plan,
        isCurrent: () => current,
        openRead: () async* {
          fail('Unexpected local read');
        },
      ),
      throwsA(isA<WorkspaceUploadCancelled>()),
    );
    expect(host.calls.where((call) => call.$1.endsWith('.start')), isEmpty);
    current = true;
    host.onChunk = () => current = false;
    await expectLater(
      client.uploadWorkspaceFile(
        review: plan,
        isCurrent: () => current,
        openRead: () async* {
          yield List.filled(_chunk + 1, 7);
        },
      ),
      throwsA(isA<WorkspaceUploadCancelled>()),
    );
    expect(host.bytes.length, _chunk);
    expect(host.completeCount, 0);
    expect(host.cancelCount, 1);
  });

  test(
    'local source length or invalid bytes abort before publication',
    () async {
      final plan = await review(client, 3);
      await expectLater(
        client.uploadWorkspaceFile(
          review: plan,
          isCurrent: () => true,
          openRead: () async* {
            yield [1, 2, 3, 4];
          },
        ),
        throwsFormatException,
      );
      expect(host.bytes, isEmpty);
      expect(host.completeCount, 0);
      expect(host.cancelCount, 1);
      await expectLater(
        client.uploadWorkspaceFile(
          review: plan,
          isCurrent: () => true,
          openRead: () async* {
            yield [1, 256, 3];
          },
        ),
        throwsFormatException,
      );
      expect(host.bytes, isEmpty);
      expect(host.completeCount, 0);
      expect(host.cancelCount, 2);
    },
  );

  test('uncertain completion is never retried', () async {
    final plan = await review(client, 3);
    host.wrong = 'complete';
    await expectLater(
      client.uploadWorkspaceFile(
        review: plan,
        isCurrent: () => true,
        openRead: () async* {
          yield [1, 2, 3];
        },
      ),
      throwsA(isA<WorkspaceUploadUnconfirmed>()),
    );
    expect(host.completeCount, 1);
    expect(host.cancelCount, 1);
  });
}
