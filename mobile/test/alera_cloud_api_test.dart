import 'dart:convert';

import 'package:alera_mobile/src/features/accounts/domain/cloud_account_session.dart';
import 'package:alera_mobile/src/features/accounts/domain/runtime_push_preferences.dart';
import 'package:alera_mobile/src/features/accounts/infra/alera_cloud_api.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';

void main() {
  test('Legacy explicit origin survives migration, conflicting origins do not', () {
    final saved = Map<String, Object?>.of(_session().toJson());
    saved.remove('cloudOrigin');
    saved['cloudBaseUrl'] = 'https://api.example';
    final restored = CloudAccountSession.fromJson(saved);
    expect(restored.cloudOrigin, 'https://api.example');
    expect(CloudAccountSession.fromJson(restored.toJson()).cloudOrigin,
        'https://api.example');
    saved['cloudOrigin'] = 'https://other.example/';
    expect(CloudAccountSession.fromJson(saved).cloudOrigin, isNull);
    saved['cloudOrigin'] = 'https://api.example/';
    expect(CloudAccountSession.fromJson(saved).cloudOrigin,
        'https://api.example/');
  });

  test('Private configuration requests never contact hosted origins or send excluded fields', () async {
    var requests = 0;
    final transport = MockClient((request) async {
      requests++;
      return http.Response('{}', 200);
    });
    for (final origin in [
      'https://api.alera.build/',
      'https://alera.build/',
      'https://sub.alera.build/',
      'https://api.alera.build./',
    ]) {
      final api = HttpAleraCloudApi(
        configuration: AleraCloudConfiguration(baseUri: Uri.parse(origin)),
        client: transport,
      );
      expect(
        () => api.configurationRequest(
          _session().copyWith(cloudOrigin: origin),
          'head',
          {},
        ),
        throwsA(isA<AleraCloudException>()),
      );
    }
    expect(requests, 0);
    final private = HttpAleraCloudApi(
      configuration: AleraCloudConfiguration(
        baseUri: Uri.parse('https://api.example/'),
      ),
      client: transport,
    );
    expect(
      () => private.configurationRequest(_session(), 'publish', {
        'document': {
          'schemaVersion': 1,
          'shared': {'agentProfiles': {}},
          'desktop': {},
          'mobile': {},
        },
      }),
      throwsStateError,
    );
    expect(requests, 0);
    await private.configurationRequest(_session(), 'publish', {
      'document': {
        'schemaVersion': 1,
        'shared': {},
        'desktop': {
          'settings': {
            'terminal': {'fontSize': 16},
          },
        },
        'mobile': {},
      },
    });
    expect(requests, 1);
  });

  test('No upstream or implicit Cloud endpoint can send a request', () async {
    var calls = 0;
    for (final url in ['', 'https://api.alera.build/', 'https://api.alera.build./',
        'https://relay.alera.build/', 'http://example.test/', 'https://user@self.example/']) {
      final api = HttpAleraCloudApi(
        configuration: AleraCloudConfiguration(baseUri: Uri.parse(url)),
        client: MockClient((request) async {
          calls++;
          return http.Response('{}', 200);
        }),
      );
      await expectLater(
        api.redeemEnrollment(code: 'test', deviceId: 'local', deviceName: 'local'),
        throwsA(isA<AleraCloudException>().having(
          (error) => error.code, 'code', 'self_hosted_cloud_required',
        )),
      );
      api.close();
    }
    expect(calls, 0);
  });

  test('Explicit self-hosted requests never follow an upstream redirect', () async {
    var calls = 0;
    final api = HttpAleraCloudApi(
      configuration: AleraCloudConfiguration(baseUri: Uri.parse('https://self.example/')),
      client: MockClient((request) async {
        calls++;
        expect(request.followRedirects, isFalse);
        return http.Response('', 307, headers: {'location': 'https://api.alera.build/'});
      }),
    );
    await expectLater(
      api.redeemEnrollment(code: 'test', deviceId: 'local', deviceName: 'local'),
      throwsA(isA<AleraCloudException>()),
    );
    expect(calls, 1);
    api.close();
  });


  test('Old or wrong-origin mobile credentials cannot leave the device', () async {
    var calls = 0;
    final api = HttpAleraCloudApi(
      configuration: AleraCloudConfiguration(baseUri: Uri.parse('https://api.example/')),
      client: MockClient((request) async { calls++; return http.Response('{}', 200); }),
    );
    final legacy = CloudAccountSession.fromJson(
      Map<String, Object?>.of(_session().toJson())..remove('cloudOrigin'),
    );
    for (final session in [legacy, _session().copyWith(cloudOrigin: 'https://api.alera.build'),
        _session().copyWith(cloudOrigin: 'https://other.example')]) {
      await expectLater(api.refreshSession(session), throwsA(isA<AleraCloudException>()
          .having((e) => e.code, 'code', 'cloud_account_origin_mismatch')));
      await expectLater(api.accountStatus(session), throwsA(isA<AleraCloudException>()));
      await expectLater(api.revokeSession(session), throwsA(isA<AleraCloudException>()));
    }
    await expectLater(api.createMobileAuthTransaction(provider: 'google', redirectUri: 'alera://callback',
      codeChallenge: 'challenge', clientId: 'phone', deviceName: 'Phone'),
      throwsA(isA<AleraCloudException>().having((e) => e.code, 'code', 'third_party_auth_disabled')));
    expect(calls, 0);
    api.close();
  });

  test('Self-hosted API rejects a relay grant targeting a different origin', () async {
    final api = HttpAleraCloudApi(
      configuration: AleraCloudConfiguration(baseUri: Uri.parse('https://api.example/')),
      client: MockClient((request) async => http.Response(jsonEncode(<String, Object?>{
        'grant':'signed-grant', 'relayUrl':'wss://api.alera.build/v1/relay/runtime-1',
        'expiresIn':120, 'accountId':'account-1', 'runtimeId':'runtime-1',
        'clientId':'mobile-1', 'clientKind':'mobile', 'clientKeyVersion':1,
        'clientPublicKey':'mobile-key','runtimePublicKey':'runtime-key',
      }),200)),
    );
    await expectLater(api.requestRelayGrant(session:_session(), runtimeId:'runtime-1'),
      throwsA(isA<AleraCloudException>().having((e)=>e.code,'code','relay_origin_mismatch')));
    api.close();
  });

  test('Redeems Enrollment Through The Versioned Mobile Endpoint', () async {
    late http.Request captured;
    final api = HttpAleraCloudApi(
      configuration: AleraCloudConfiguration(
        baseUri: Uri.parse('https://api.example/'),
      ),
      client: MockClient((request) async {
        captured = request;
        return http.Response(
          jsonEncode(<String, Object?>{
            'runtimeId': 'runtime-1',
            'accessToken': 'access',
            'refreshToken': 'refresh',
            'expiresIn': 900,
            'account': <String, Object?>{
              'id': 'account-1',
              'email': 'dev@example.com',
            },
          }),
          200,
        );
      }),
    );

    final result = await api.redeemEnrollment(
      code: 'one-time',
      deviceId: 'device-1',
      deviceName: 'Alera Mobile',
    );

    expect(captured.url.path, '/v1/mobile/enrollments/redeem');
    expect(jsonDecode(captured.body), <String, Object?>{
      'code': 'one-time',
      'deviceId': 'device-1',
      'deviceName': 'Alera Mobile',
    });
    expect(result.runtimeId, 'runtime-1');
    expect(result.session.cloudOrigin, 'https://api.example/');
    expect(CloudAccountSession.fromJson(result.session.toJson()).cloudOrigin, 'https://api.example/');
  });

  test('Subscription Carries Bearer And Explicit Categories', () async {
    late http.Request captured;
    final api = HttpAleraCloudApi(
      configuration: AleraCloudConfiguration(
        baseUri: Uri.parse('https://api.example/'),
      ),
      client: MockClient((request) async {
        captured = request;
        return http.Response('{}', 204);
      }),
    );

    await api.putSubscription(
      session: _session(),
      runtimeId: 'runtime/1',
      preferences: const RuntimePushPreferences(attention: true, done: true),
    );

    expect(captured.url.path, '/v1/mobile/subscriptions/runtime%2F1');
    expect(captured.headers['authorization'], 'Bearer access');
    expect(jsonDecode(captured.body), <String, Object?>{
      'categories': <String, Object?>{
        'attention': true,
        'done': true,
        'terminalExit': false,
      },
    });
  });

  test('Push Token Uses Idempotent Put And Supports Removal', () async {
    final methods = <String>[];
    final api = HttpAleraCloudApi(
      configuration: AleraCloudConfiguration(
        baseUri: Uri.parse('https://api.example/'),
      ),
      client: MockClient((request) async {
        methods.add(request.method);
        return http.Response('{}', 204);
      }),
    );

    await api.registerPushToken(
      session: _session(),
      token: 'fcm-token',
      platform: 'android',
    );
    await api.deletePushToken(_session());

    expect(methods, <String>['PUT', 'DELETE']);
  });

  test('Revokes The Remote Session Before Local Account Removal', () async {
    late http.Request captured;
    final api = HttpAleraCloudApi(
      configuration: AleraCloudConfiguration(
        baseUri: Uri.parse('https://api.example/'),
      ),
      client: MockClient((request) async {
        captured = request;
        return http.Response('{}', 204);
      }),
    );

    await api.revokeSession(_session());

    expect(captured.method, 'POST');
    expect(captured.url.path, '/v1/auth/revoke');
    expect(jsonDecode(captured.body), <String, Object?>{
      'refreshToken': 'refresh',
    });
  });

  test('Maps Structured Cloud Failures', () async {
    final api = HttpAleraCloudApi(
      configuration: AleraCloudConfiguration(
        baseUri: Uri.parse('https://api.example/'),
      ),
      client: MockClient(
        (_) async => http.Response(
          '{"error":{"code":"quota_exceeded","message":"Daily Quota Reached"}}',
          429,
        ),
      ),
    );

    expect(
      () => api.accountStatus(_session()),
      throwsA(
        isA<AleraCloudException>()
            .having((error) => error.statusCode, 'status', 429)
            .having((error) => error.code, 'code', 'quota_exceeded'),
      ),
    );
  });

  test('Relay Endpoints Discover Identities And Decode Grants', () async {
    final paths = <String>[];
    final api = HttpAleraCloudApi(
      configuration: AleraCloudConfiguration(
        baseUri: Uri.parse('https://api.example/'),
      ),
      client: MockClient((request) async {
        paths.add(request.url.path);
        if (request.url.path == '/v1/mobile/runtimes') {
          return http.Response(
            jsonEncode(<String, Object?>{
              'runtimes': <Map<String, Object?>>[
                <String, Object?>{
                  'id': 'runtime-1',
                  'name': 'Alera Dev',
                  'lastSeenAt': '2026-08-03T00:00:00Z',
                  'relayPublicKey': 'runtime-key',
                  'relayKeyVersion': 1,
                },
              ],
            }),
            200,
          );
        }
        if (request.url.path == '/v1/relay/identity') {
          return http.Response(
            jsonEncode(<String, Object?>{
              'clientId': 'mobile-1',
              'clientKind': 'mobile',
              'publicKey': 'mobile-key',
              'keyVersion': 1,
            }),
            200,
          );
        }
        return http.Response(
          jsonEncode(<String, Object?>{
            'grant': 'signed-grant',
            'relayUrl': 'wss://api.example/v1/relay/runtime-1',
            'expiresIn': 120,
            'accountId': 'account-1',
            'runtimeId': 'runtime-1',
            'clientId': 'mobile-1',
            'clientKind': 'mobile',
            'clientKeyVersion': 1,
            'clientPublicKey': 'mobile-key',
            'runtimePublicKey': 'runtime-key',
          }),
          200,
        );
      }),
    );

    final relayApi = api as AleraRelayCloudApi;
    final runtimes = await relayApi.discoverRuntimes(_session());
    final identity = await relayApi.registerRelayIdentity(
      session: _session(),
      publicKey: 'mobile-key',
      keyVersion: 1,
    );
    final grant = await relayApi.requestRelayGrant(
      session: _session(),
      runtimeId: 'runtime-1',
    );

    expect(runtimes.single.relayKeyVersion, 1);
    expect(identity.clientKind, 'mobile');
    expect(grant.runtimePublicKey, 'runtime-key');
    expect(paths, <String>[
      '/v1/mobile/runtimes',
      '/v1/relay/identity',
      '/v1/relay/grants',
    ]);
  });
}

CloudAccountSession _session() {
  return CloudAccountSession(
    account: const CloudAccountProfile(
      id: 'account-1',
      email: 'dev@example.com',
    ),
    accessToken: 'access',
    cloudOrigin: 'https://api.example/',
    refreshToken: 'refresh',
    accessTokenExpiresAt: .utc(2026, 8),
  );
}
