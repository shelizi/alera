import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/core/mobile_protocol.dart';
import 'package:alera_mobile/src/features/hosts/domain/pairing_offer.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test(
    'legacy reply and additive range negotiation use the shared protocol',
    () {
      expect(negotiatedMobileProtocolVersion({'protocolVersion': 1}), 1);
      expect(negotiatedMobileProtocolVersion({}), 1);
      expect(
        negotiatedMobileProtocolVersion({
          'protocolVersion': 1,
          'minProtocolVersion': 1,
          'maxProtocolVersion': 5,
        }),
        1,
      );
      expect(
        negotiatedMobileProtocolVersion({
          'protocolVersion': 3,
          'minProtocolVersion': 2,
          'maxProtocolVersion': 5,
        }, clientMax: 3),
        3,
      );
    },
  );

  test('reject incompatible, inconsistent, partial and malformed replies', () {
    for (final payload in <Map<String, Object?>>[
      {'protocolVersion': 0},
      {'protocolVersion': 2},
      {'protocolVersion': null},
      {'protocolVersion': '1'},
      {'protocolVersion': 1, 'minProtocolVersion': 1},
      {'minProtocolVersion': 1, 'maxProtocolVersion': 1},
      {'protocolVersion': 1, 'minProtocolVersion': 2, 'maxProtocolVersion': 3},
      {'protocolVersion': 1, 'minProtocolVersion': 0, 'maxProtocolVersion': 2},
      {'protocolVersion': 1, 'minProtocolVersion': 2, 'maxProtocolVersion': 1},
    ]) {
      expect(
        () => negotiatedMobileProtocolVersion(payload),
        throwsFormatException,
        reason: payload.toString(),
      );
    }
    expect(
      () => negotiatedMobileProtocolVersion({
        'protocolVersion': 1,
        'minProtocolVersion': 1,
        'maxProtocolVersion': 3,
      }, clientMax: 2),
      throwsFormatException,
    );
  });

  test('QR schema is independent of RPC and still rejects unknown formats', () {
    final offer = <String, Object?>{
      'v': aleraMobilePairingFormatVersion,
      'pairingId': 'pair-test',
      'endpoint': 'wss://example.test:6768',
      'runtimeId': 'host-test',
      'hostName': 'Test Host',
      'pairingSecret': 'test-only',
      'expiresAt': DateTime.now()
          .toUtc()
          .add(const Duration(minutes: 5))
          .toIso8601String(),
    };
    expect(
      PairingOffer.fromJson(offer).version,
      aleraMobilePairingFormatVersion,
    );
    expect(
      () => PairingOffer.fromJson({...offer, 'v': 999}),
      throwsFormatException,
    );
  });

  test(
    'real direct hello interoperates with legacy and range-aware Hosts',
    () async {
      for (final reply in <Map<String, Object?>>[
        {
          'protocolVersion': 1,
          'runtimeCapabilities': [mobileTabRenameCapability],
        },
        {
          'protocolVersion': 1,
          'minProtocolVersion': 1,
          'maxProtocolVersion': 3,
          'runtimeCapabilities': [mobileTabRenameCapability],
        },
      ]) {
        final (client, hello) = await connectTestHost(reply);
        try {
          await client.authenticate(
            deviceId: 'test-device',
            deviceToken: 'test-token',
          );
          final request = await hello;
          expect(request['protocolVersion'], 1);
          expect(request['minProtocolVersion'], 1);
          expect(request['maxProtocolVersion'], 1);
          expect(client.negotiatedProtocolVersion, 1);
          expect(client.supportsTabRename, isTrue);
          expect(client.supportsRuntimeRestart, isFalse);
        } finally {
          await client.dispose();
        }
      }
    },
  );

  test('incompatible Host does not activate advertised capabilities', () async {
    final (client, _) = await connectTestHost({
      'protocolVersion': 2,
      'minProtocolVersion': 2,
      'maxProtocolVersion': 3,
      'runtimeCapabilities': [mobileTabRenameCapability],
    });
    try {
      await expectLater(
        client.authenticate(deviceId: 'test-device', deviceToken: 'test-token'),
        throwsFormatException,
      );
      expect(client.negotiatedProtocolVersion, isNull);
      expect(client.supportsTabRename, isFalse);
      expect(client.isConnectionUsable, isFalse);
    } finally {
      await client.dispose();
    }
  });
}

Future<(MobileRuntimeClient, Future<Map<String, Object?>>)> connectTestHost(
  Map<String, Object?> reply,
) async {
  final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
  final hello = Completer<Map<String, Object?>>();
  final sockets = <WebSocket>[];
  final subscription = server.listen((request) async {
    final socket = await WebSocketTransformer.upgrade(request);
    sockets.add(socket);
    socket.listen((raw) {
      final message = jsonDecode(raw as String) as Map<String, Object?>;
      // The real client may send diagnostic requests while it is closing.
      // This fixture only exercises the hello response.
      if (message['type'] != 'mobile.hello') return;
      if (!hello.isCompleted) {
        hello.complete(message['payload']! as Map<String, Object?>);
      }
      if (socket.readyState == WebSocket.open) {
        socket.add(
          jsonEncode({'id': message['id'], 'ok': true, 'payload': reply}),
        );
      }
    });
  });
  addTearDown(() async {
    await subscription.cancel();
    for (final socket in sockets) {
      await socket.close();
    }
    await server.close(force: true);
  });
  final client = await MobileRuntimeClient.connect(
    'ws://127.0.0.1:${server.port}',
  );
  return (client, hello.future);
}
