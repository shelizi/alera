import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alera_configuration/alera_configuration.dart';
import 'package:alera_mobile/src/features/configuration_sync/infra/mobile_configuration_target.dart';
import 'package:alera_mobile/src/features/accounts/domain/cloud_account_session.dart';
import 'package:alera_mobile/src/features/accounts/infra/alera_cloud_api.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/runtime/infra/relay_crypto.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'package:shared_preferences_platform_interface/in_memory_shared_preferences_async.dart';
import 'package:shared_preferences_platform_interface/shared_preferences_async_platform_interface.dart';

Future<void> _until(bool Function() ready, Duration deadline) async {
  final watch = Stopwatch()..start();
  while (!ready()) {
    if (watch.elapsed >= deadline) {
      throw TimeoutException('Fixture state deadline');
    }
    await Future<void>.delayed(const Duration(milliseconds: 100));
  }
}

Future<void> _mark(
  Directory dir,
  String name,
  Map<String, Object?> value,
) async {
  final path = '${dir.path}/$name';
  final temp = File('$path.tmp');
  await temp.writeAsString(jsonEncode(value), flush: true);
  await temp.rename(path);
}

Future<Map<String, Object?>> _read(Directory dir, String name) async {
  final file = File('${dir.path}/$name');
  await _until(file.existsSync, const Duration(seconds: 30));
  return Map<String, Object?>.from(
    jsonDecode(await file.readAsString()) as Map,
  );
}

void main() {
  final fixture = Platform.environment['ALERA_PRIVATE_RELAY_FIXTURE_DIR'];
  test(
    'Production mobile client uses private SQLite cloud and real Host dispatcher',
    () async {
      final dir = Directory(fixture!);
      final config = await _read(dir, 'cloud.json');
      final origin = Uri.parse(config['origin'] as String);
      expect(origin.scheme, 'http');
      expect(origin.host, '127.0.0.1');
      final runtime = config['runtimeId'] as String;
      final enrollment = await _read(dir, 'enrollment.json');
      expect(enrollment['cloudBaseUrl'], config['origin']);
      expect(enrollment['runtimeId'], runtime);
      final api = HttpAleraCloudApi(
        configuration: AleraCloudConfiguration(baseUri: origin),
      );
      final clients = <MobileRuntimeClient>[];
      addTearDown(() async {
        for (final client in clients) {
          await client.dispose();
        }
        api.close();
      });
      Future<CloudEnrollmentResult> redeem() => api.redeemEnrollment(
        code: enrollment['code'] as String,
        deviceId: 'cloud-phone',
        deviceName: 'Fixture Phone',
      );
      final result = await redeem();
      expect(result.runtimeId, runtime);
      expect(result.session.account.id, config['accountId']);
      expect(
        result.session.cloudOrigin,
        normalizeCloudOrigin(origin.toString()).toString(),
      );
      await expectLater(redeem(), throwsA(isA<AleraCloudException>()));
      await File('${dir.path}/enrollment.json').delete();
      var session = result.session;
      final identity = await RelayIdentityKeyPair.generate();
      final registered = await api.registerRelayIdentity(
        session: session,
        publicKey: base64UrlNoPadding(identity.publicBytes),
        keyVersion: 1,
      );
      expect(registered.clientId, 'cloud-phone');
      expect(registered.clientKind, 'mobile');
      expect(registered.publicKey, base64UrlNoPadding(identity.publicBytes));
      Future<CloudRelayGrant> grant() =>
          api.requestRelayGrant(session: session, runtimeId: runtime);
      await expectLater(grant(), throwsA(isA<AleraCloudException>()));
      await expectLater(
        api.discoverRuntimes(session),
        throwsA(isA<AleraCloudException>()),
      );
      await _mark(dir, 'mobile-pending.json', {'registered': true});
      await _read(dir, 'mobile-approved.json');
      final runtimes = await api.discoverRuntimes(session);
      expect(runtimes.map((r) => r.id), contains(runtime));
      final oldRefresh = session.refreshToken;
      session = await api.refreshSession(session);
      // Do not log or compare token strings with a failure message.
      expect(session.refreshToken != oldRefresh, isTrue);
      expect(
        session.cloudOrigin,
        normalizeCloudOrigin(origin.toString()).toString(),
      );

      // Exercise the real mobile sync engine and preference repository, with
      // only the platform preference store replaced by an isolated memory fixture.
      SharedPreferencesAsyncPlatform.instance =
          InMemorySharedPreferencesAsync.empty();
      SharedPreferences.setMockInitialValues({});
      final prefs = SharedPreferencesAsync();
      await prefs.setString(
        'aiDictation.settings',
        jsonEncode({
          'language': 'ja',
          'localModelId': 'whisper-large',
          'remoteAudioConsentVersion': 2,
        }),
      );
      final phone = MobileConfigurationTarget(
        accountId: session.account.id,
        onApplied: () {},
        ensureAccount: () async {
          expect(session.account.id, config['accountId']);
        },
      );
      final cloud = RpcConfigurationCloud(
        (action, payload) => api.configurationRequest(session, action, payload),
      );
      final sync = ConfigurationSyncService(
        cloud: cloud,
        target: phone,
        preferencesOnly: true,
        privateOrigin: origin.origin,
      );
      // The real private server limits the configuration lane per source IP.
      await Future<void>.delayed(const Duration(seconds: 5));
      final review = await sync.review();
      expect(review.head!.revision, 1);
      review.merge.chooseAll(ConfigurationChoice.local);
      await sync.apply(review, upload: true);
      final updated = (await cloud.head())!;
      expect(updated.revision, 2);
      expect(
        updated.document.json['desktop'],
        review.head!.document.json['desktop'],
      );
      expect(
        jsonMap(
          jsonMap(
            jsonMap(updated.document.json['desktop'])['settings'],
          )['terminal'],
        )['fontSize'],
        18,
      );
      expect(
        jsonMap(
          jsonMap(updated.document.json['mobile'])['dictation'],
        )['language'],
        'ja',
      );
      requirePrivatePreferences(updated.document);
      final saved = jsonMap(
        jsonDecode((await prefs.getString('aiDictation.settings'))!),
      );
      expect(saved['localModelId'], 'whisper-large');
      expect(saved['remoteAudioConsentVersion'], 2);
      expect((await phone.read()).pending, isNull);
      await _mark(dir, 'mobile-preferences-published.json', {'revision': 2});
      await _read(dir, 'host-preferences-done.json');
      final latest = (await cloud.head())!;
      expect(latest.revision, 3);
      expect(
        jsonMap(
          jsonMap(
            jsonMap(latest.document.json['desktop'])['settings'],
          )['terminal'],
        )['fontSize'],
        20,
      );
      expect(latest.document.json['mobile'], updated.document.json['mobile']);
      expect((await cloud.history()).map((row) => row['revision']), [3, 2, 1]);
      // ignore: avoid_print
      print('PRIVATE_PREFERENCES_MOBILE_OK: real revisions 1 → 2 → 3');

      var renewalRequests = 0;
      Future<CloudRelayGrant> renewal() {
        renewalRequests++;
        return grant();
      }

      Future<MobileRuntimeClient> connect(CloudRelayGrant initial) async {
        final client = await MobileRuntimeClient.connectRelay(
          grant: initial,
          identity: identity,
          requestGrant: renewal,
        );
        clients.add(client);
        final hello = await client.authenticateRelay(
          cloudDeviceId: 'cloud-phone',
        );
        expect(hello['authenticated'], isTrue);
        expect(hello['binaryFrames'], isTrue);
        expect((hello['device'] as Map)['id'], 'cloud-phone');
        expect(
          client.runtimeCapabilities,
          contains('relayAuthorizationRenewalV1'),
        );
        return client;
      }

      Future<void> probe(MobileRuntimeClient client) async {
        final status = await client.requestMap('mobile.status.get', {
          'includeNetworkStatus': false,
        });
        expect(status['runtimeHostActive'], isTrue);
        expect((status['relayStatus'] as Map)['state'], 'connected');
        final peers = status['connectedRelayDevices'] as List;
        expect(
          peers.where((p) => (p as Map)['id'] == 'cloud-phone'),
          hasLength(1),
        );
      }

      final firstGrant = await grant();
      final first = await connect(firstGrant);
      await probe(first);
      // A real remote peer cannot administer the local cloud or mint another
      // phone's enrollment. Host route policy, not a fake echo server, answers.
      await expectLater(
        first.requestMap('privateCloud.status'),
        throwsA(anything),
      );
      for (final action in [
        'nativeReview',
        'nativeHistory',
        'nativeApply',
        'nativeRetry',
      ]) {
        await expectLater(
          first.requestMap('configuration.cloud.$action', {
            'accountId': session.account.id,
            'expectedOrigin': origin.origin,
            'operation': {},
          }),
          throwsA(anything),
        );
      }
      await expectLater(
        first.requestMap('mobile.cloudEnrollment.create'),
        throwsA(anything),
      );

      // Obtain a new grant and handshake for a replacement socket.
      final nextGrant = await grant();
      final client = await connect(nextGrant);
      await _until(
        () => !first.isConnectionUsable,
        const Duration(seconds: 12),
      );
      await probe(client);
      expect(client.isConnectionUsable, isTrue);
      final seconds = int.parse(
        Platform.environment['ALERA_PRIVATE_RELAY_RENEWAL_SECONDS'] ?? '0',
      );
      expect(seconds, inInclusiveRange(0, 130));
      final watch = Stopwatch()..start();
      var probes = 0;
      while (watch.elapsed.inSeconds < seconds) {
        await Future<void>.delayed(const Duration(seconds: 1));
        await probe(client);
        probes++;
      }
      if (seconds >= 121) {
        expect(renewalRequests, greaterThanOrEqualTo(1));
        expect(client.isConnectionUsable, isTrue);
      }

      // Revoking the real SQLite token family retires the live socket.
      await api.revokeSession(session);
      final revoked = Stopwatch()..start();
      await _until(
        () => !client.isConnectionUsable,
        const Duration(seconds: 12),
      );
      await expectLater(grant(), throwsA(isA<AleraCloudException>()));
      await _mark(dir, 'mobile-done.json', {
        'probes': probes,
        'renewals': renewalRequests,
        'revocationMs': revoked.elapsedMilliseconds,
      });
      // ignore: avoid_print
      print(
        'PRIVATE_MOBILE_OK: ${probes + 2} status probes, $renewalRequests renewal requests, revocation ${revoked.elapsedMilliseconds} ms',
      );
    },
    skip: fixture == null
        ? 'Run tool/testing/private_relay_integration.mjs'
        : false,
    timeout: const Timeout(Duration(seconds: 180)),
  );
}
