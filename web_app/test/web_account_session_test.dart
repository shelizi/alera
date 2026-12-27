import 'dart:convert';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/account/application/web_account_session.dart';
import 'package:alera_web/src/features/account/infra/device_identity_store.dart';
import 'package:alera_web/src/features/account/infra/web_session_store.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';

class _MemoryIdentities(final BrowserDeviceIdentity identity)
    implements DeviceIdentityStore {
  @override
  Future<BrowserDeviceIdentity> loadOrCreate() async => identity;

  @override
  Future<BrowserDeviceIdentity> replace() async =>
      BrowserDeviceIdentity(deviceId: 'fresh', key: identity.key);
}

class _MemorySessions implements WebSessionStore {
  String? saved;

  @override
  Future<String?> load() async => saved;

  @override
  void save(String session, {bool? remember}) {
    saved = session;
    remembered = remember ?? remembered;
  }

  @override
  bool remembered = false;

  @override
  bool get openElsewhere => false;

  @override
  void clear() => saved = null;
}

/// The private server's HTTP surface, as this client uses it.
class _Server {
  int accessTokenSeconds = 900;
  bool approved = true;
  String? removedDevice;
  String? challengeKey;
  String validToken = 'access-1';
  int refreshes = 0;
  bool refuseRefresh = false;
  final paths = <String>[];
  final bodies = <String, Map<String, Object?>>{};

  Map<String, Object?> _tokens(int generation) => {
    'accessToken': 'access-$generation',
    'refreshToken': 'refresh-$generation',
    'expiresIn': accessTokenSeconds,
  };

  Future<http.Response> handle(http.Request request) async {
    final path = request.url.path;
    paths.add(path);
    final body = request.body.isEmpty
        ? const <String, Object?>{}
        : jsonDecode(request.body) as Map<String, Object?>;
    bodies[path] = body;
    http.Response json(Object value, [int status = 200]) =>
        http.Response(jsonEncode(value), status);
    http.Response error(int status, String code) => json({
      'error': {'code': code, 'message': code},
    }, status);
    switch (path) {
      case '/v1/auth/local/login' when body['clientId'] == removedDevice:
        return error(403, 'private_account_required');
      case '/v1/auth/local/login':
        return json({
          'account': {'id': 'account', 'email': body['login']},
          ..._tokens(1),
        });
      case '/v1/auth/revoke':
        return http.Response('', 204);
      case '/v1/auth/refresh' when refuseRefresh:
        return error(401, 'invalid_refresh_token');
      case '/v1/auth/refresh':
        refreshes++;
        accessTokenSeconds = 900;
        validToken = 'access-${refreshes + 1}';
        return json(_tokens(refreshes + 1));
    }
    if (request.headers['authorization'] != 'Bearer $validToken') {
      return error(401, 'invalid_access_token');
    }
    return switch (path) {
      '/v1/relay/identity' => json({
        'clientId': bodies['/v1/auth/local/login']!['clientId'],
        'clientKind': 'mobile',
        'publicKey': body['publicKey'],
        'keyVersion': body['keyVersion'],
      }),
      '/v1/mobile/runtimes' when approved => json({'runtimes': <Object>[]}),
      '/v1/mobile/runtimes' => error(403, 'relay_disabled'),
      '/v1/devices/challenge' => json({
        'challengeId': 'challenge-1',
        'publicKey': challengeKey,
      }),
      '/v1/devices/change' => http.Response('', 204),
      _ => error(404, 'not_found'),
    };
  }
}

void main() {
  late _Server server;
  late BrowserDeviceIdentity identity;
  late _MemorySessions store;

  setUp(() async {
    server = _Server();
    store = _MemorySessions();
    identity = BrowserDeviceIdentity(
      deviceId: 'browser-1',
      key: await RelayIdentityKeyPair.generate(),
    );
  });

  HttpAleraCloudApi api() => HttpAleraCloudApi(
    configuration: AleraCloudConfiguration(
      baseUri: Uri.parse('https://alera.example.test'),
    ),
    client: MockClient(server.handle),
  );

  Future<WebAccountSession?> reload() => WebAccountSession.restore(
    api: api(),
    identities: _MemoryIdentities(identity),
    store: store,
  );

  Future<WebAccountSession> signIn() => WebAccountSession.signIn(
    api: api(),
    identities: _MemoryIdentities(identity),
    store: store,
    login: 'owner@example.test',
    password: 'a long password',
  );

  test('sign-in registers this browser key before listing hosts', () async {
    final session = await signIn();
    expect(await session.listHosts(), isEmpty);
    expect(server.paths, [
      '/v1/auth/local/login',
      '/v1/relay/identity',
      '/v1/mobile/runtimes',
    ]);
    expect(
      server.bodies['/v1/auth/local/login'],
      containsPair('clientId', 'browser-1'),
    );
    expect(session.email, 'owner@example.test');
  });

  test('an unapproved browser is reported as waiting for approval', () async {
    server.approved = false;
    final session = await signIn();
    await expectLater(
      session.listHosts(),
      throwsA(isA<BrowserApprovalRequired>()),
    );
  });

  test('concurrent requests share one refresh of a rejected token', () async {
    final session = await signIn();
    server.validToken = 'revoked-elsewhere';
    await Future.wait([session.listHosts(), session.listHosts()]);
    expect(server.refreshes, 1);
  });

  test('a reload resumes with the most recently rotated tokens', () async {
    final session = await signIn();
    server.validToken = 'expired';
    await session.listHosts();
    final resumed = await reload();
    server.paths.clear();
    expect(await resumed!.listHosts(), isEmpty);
    expect(resumed.email, 'owner@example.test');
    expect(server.paths, ['/v1/mobile/runtimes']);
  });

  test('signing out leaves nothing to resume', () async {
    await (await signIn()).signOut();
    expect(await reload(), isNull);
  });

  test('a session the server refuses to renew ends', () async {
    await signIn();
    server
      ..validToken = 'revoked'
      ..refuseRefresh = true;
    final resumed = (await reload())!;
    await expectLater(resumed.listHosts(), throwsA(isA<AleraCloudException>()));
    await resumed.ended;
    expect(store.saved, isNull);
  });

  test('a session of another device or a damaged one is dropped', () async {
    await signIn();
    identity = BrowserDeviceIdentity(deviceId: 'browser-2', key: identity.key);
    expect(await reload(), isNull);
    expect(store.saved, isNull);
    store.saved = '{';
    expect(await reload(), isNull);
  });

  test('an expiring token is refreshed before it is used', () async {
    server.accessTokenSeconds = 30;
    final session = await signIn();
    expect(server.refreshes, 1);
    await session.listHosts();
    expect(server.refreshes, 1);
  });

  test('a removed browser signs in again as a new device', () async {
    server.removedDevice = 'browser-1';
    final session = await signIn();
    expect(session.identity.deviceId, 'fresh');
    expect(
      server.bodies['/v1/auth/local/login'],
      containsPair('clientId', 'fresh'),
    );
  });

  test('a device change is bound to this browser key and target', () async {
    final serverKey = await RelayIdentityKeyPair.fromPrivate(.filled(32, 2));
    server.challengeKey = base64UrlNoPadding(serverKey.publicBytes);
    final session = await signIn();
    final phone = CloudDevice(
      id: 'phone',
      isHost: false,
      name: 'Phone',
      approved: true,
      online: false,
      lastSeenAt: .utc(2026),
    );
    await session.changeDevice(phone, .rename, value: '手機');
    expect(server.bodies['/v1/devices/change'], {
      'challengeId': 'challenge-1',
      'proof': await deviceKeyProof(
        identity: identity.key,
        challengeKey: server.challengeKey!,
        fields: [
          'challenge-1',
          'account',
          'browser-1',
          'rename',
          'mobile',
          'phone',
          '手機',
        ],
      ),
      'action': 'rename',
      'kind': 'mobile',
      'id': 'phone',
      'value': '手機',
    });
  });
}
