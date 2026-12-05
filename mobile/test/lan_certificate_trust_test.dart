import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/core/mobile_protocol.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_device_credentials.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/hosts/domain/pairing_offer.dart';
import 'package:alera_mobile/src/features/runtime/infra/lan_certificate_trust.dart';
import 'package:test/test.dart';

// Public, deliberately non-production self-signed test identity.
const _certificate = '''
-----BEGIN CERTIFICATE-----
MIIBUDCB96ADAgECAhRrqcca28CAYw2Kt5cRqbB0jIndhjAKBggqhkjOPQQDAjAe
MRwwGgYDVQQDDBNBbGVyYSBMQU4gVEVTVCBPTkxZMB4XDTIwMDEwMTAwMDAwMFoX
DTQwMDEwMTAwMDAwMFowHjEcMBoGA1UEAwwTQWxlcmEgTEFOIFRFU1QgT05MWTBZ
MBMGByqGSM49AgEGCCqGSM49AwEHA0IABAQAbhh+8MM7XQ+k1qn6CVsqxn8DUMSz
86K+YVPUGfmPDxoXJcvp6lhB4b5o8CutfAkGtqPWs2hASds/r5f54umjEzARMA8G
A1UdEQQIMAaHBH8AAAEwCgYIKoZIzj0EAwIDSAAwRQIgWHtgC1VVR/OMAb6802JW
EPM3ZqZQUxHMTnYSuqqh57UCIQCQFtJaQJUmkIEVOiIRcbnpkWIGN09XB5Jictvl
fUZ9Mw==
-----END CERTIFICATE-----
''';
const _testKey = '''
-----BEGIN PRIVATE KEY-----
MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgvQTjeOWocTZkEXef
IP0vY7QL7mvQYy7SodFstXhhLqyhRANCAAQEAG4YfvDDO10PpNap+glbKsZ/A1DE
s/OivmFT1Bn5jw8aFyXL6epYQeG+aPArrXwJBraj1rNoQEnbP6+X+eLp
-----END PRIVATE KEY-----
''';
const _pin = '2e16ad5885051cb461a716d671be9d5f6e2c8eb2e7aaa3df2ec1f7813b4b0d87';

Map<String, Object?> _offer(String endpoint, {String? pin = _pin}) => {
  'v': aleraMobileProtocolVersion,
  'pairingId': 'pair-test',
  'endpoint': endpoint,
  'endpointNetwork': 'lan',
  'runtimeId': 'runtime-test',
  'hostName': 'LAN test',
  'pairingSecret': 'test-only',
  'expiresAt': DateTime.now()
      .toUtc()
      .add(const Duration(minutes: 5))
      .toIso8601String(),
  'serverCertificateSha256': ?pin,
};

void main() {
  test('LAN offers require WSS, private IPv4 and a valid pin', () {
    for (final endpoint in [
      'wss://192.168.1.10:6768',
      'wss://10.8.0.2:6768',
      'wss://172.16.0.2:6768',
    ]) {
      final offer = PairingOffer.fromJson(_offer(endpoint));
      expect(offer.serverCertificateSha256, _pin);
    }
    for (final endpoint in [
      'ws://192.168.1.10:6768',
      'wss://8.8.8.8:6768',
      'wss://127.0.0.1:6768',
      'wss://192.168.1.10:6768?redirect=1',
    ]) {
      expect(
        () => PairingOffer.fromJson(_offer(endpoint)),
        throwsFormatException,
      );
    }
    for (final pin in <String?>[null, 'bad', '${_pin}0']) {
      expect(
        () =>
            PairingOffer.fromJson(_offer('wss://192.168.1.10:6768', pin: pin)),
        throwsFormatException,
      );
    }
  });

  test('LAN pin survives pairing and all profile copies', () {
    final offer = PairingOffer.fromJson(_offer('wss://192.168.1.10:6768'));
    final profile = PairedHostProfile.fromPairingResult(
      offer,
      const PairedDeviceCredentials(
        deviceId: 'device-test',
        displayName: 'test',
        runtimeId: 'runtime-test',
        deviceToken: 'test-only',
      ),
    );
    for (final copy in [
      profile,
      profile.withAlias('alias'),
      profile.withCloudAccount('account'),
      profile.withDiscovery(stale: true),
      PairedHostProfile.fromJson(profile.toJson()),
    ]) {
      expect(copy.serverCertificateSha256, _pin);
      expect(copy.endpointNetwork, 'lan');
    }
    expect(
      () => PairedHostProfile.fromJson(
        profile.toJson()..remove('serverCertificateSha256'),
      ),
      throwsFormatException,
    );
  });

  test('real TLS WebSocket accepts exact pin and rejects wrong pin', () async {
    final context = SecurityContext()
      ..useCertificateChainBytes(utf8.encode(_certificate))
      ..usePrivateKeyBytes(utf8.encode(_testKey));
    final server = await HttpServer.bindSecure(
      InternetAddress.loopbackIPv4,
      0,
      context,
    );
    final sockets = <WebSocket>[];
    var upgrades = 0;
    server.listen((request) async {
      final socket = await WebSocketTransformer.upgrade(request);
      sockets.add(socket);
      upgrades++;
      socket.listen(socket.add);
    }, onError: (Object _) {});
    final uri = Uri.parse('wss://127.0.0.1:${server.port}');
    try {
      final wrong = LanCertificateTrust(uri, '0' * 64);
      final wrongClient = wrong.createHttpClient();
      try {
        await expectLater(
          WebSocket.connect(uri.toString(), customClient: wrongClient),
          throwsA(anything),
        );
        expect(wrong.verified, isFalse);
        expect(upgrades, 0);
      } finally {
        wrongClient.close(force: true);
      }
      final correct = LanCertificateTrust(uri, _pin);
      final client = correct.createHttpClient();
      try {
        final socket = await WebSocket.connect(
          uri.toString(),
          customClient: client,
        );
        expect(correct.verified, isTrue);
        client.close(force: false);
        socket.add('roundtrip');
        expect(
          await socket.first.timeout(const Duration(seconds: 5)),
          'roundtrip',
        );
        await socket.close();
        expect(upgrades, 1);
      } finally {
        client.close(force: true);
      }
    } finally {
      for (final socket in sockets) {
        await socket.close();
      }
      await server.close(force: true);
    }
  });
}
