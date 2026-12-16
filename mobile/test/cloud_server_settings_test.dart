import 'package:alera_mobile/src/app/localization/mobile_locale.dart';
import 'package:flutter_localizations/flutter_localizations.dart';

import 'dart:convert';

import 'package:alera_mobile/src/features/accounts/domain/cloud_account_session.dart';
import 'package:alera_mobile/src/features/accounts/infra/alera_cloud_api.dart';
import 'package:alera_mobile/src/features/accounts/infra/cloud_server_settings.dart';
import 'package:alera_mobile/src/features/accounts/infra/local_cloud_account_repository.dart';
import 'package:alera_mobile/src/features/accounts/infra/local_cloud_relay_identity_repository.dart';
import 'package:alera_mobile/src/features/accounts/presentation/cloud_server_dialog.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';

void main() {
  testWidgets(
    'locale change retains unsaved cloud origin without persistence',
    (tester) async {
      final settings = CloudServerSettings(store: _Memory());
      final active = await settings.load();
      final locale = ValueNotifier<Locale>(const Locale('en'));
      addTearDown(locale.dispose);
      final dialog = CloudServerDialog(active: active, settings: settings);
      await tester.pumpWidget(
        ValueListenableBuilder<Locale>(
          valueListenable: locale,
          builder: (_, language, _) => MaterialApp(
            locale: language,
            supportedLocales: mobileSupportedLocales,
            localizationsDelegates: GlobalMaterialLocalizations.delegates,
            home: Scaffold(body: dialog),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byType(TextField),
        'https://private.example.test:8443',
      );
      await tester.pump();
      final controller = tester
          .widget<TextField>(find.byType(TextField))
          .controller!;
      locale.value = const Locale('zh', 'TW');
      await tester.pumpAndSettle();
      expect(find.text('雲端伺服器'), findsOneWidget);
      expect(find.text('伺服器網址'), findsOneWidget);
      expect(
        tester.widget<TextField>(find.byType(TextField)).controller,
        same(controller),
      );
      expect(controller.text, 'https://private.example.test:8443');
      expect((await settings.load()).baseUri, active.baseUri);
      locale.value = const Locale('ja', 'JP');
      await tester.pumpAndSettle();
      expect(find.text('クラウドサーバー'), findsOneWidget);
      expect(controller.text, 'https://private.example.test:8443');
      expect((await settings.load()).baseUri, active.baseUri);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox());
    },
  );

  test('Cloud URL accepts only canonical HTTPS or loopback origins', () {
    expect(
      normalizeCloudOrigin(' HTTPS://EXAMPLE.TEST:443/ ').toString(),
      'https://example.test/',
    );
    expect(
      normalizeCloudOrigin('http://127.0.0.1:6769').toString(),
      'http://127.0.0.1:6769/',
    );
    expect(
      normalizeCloudOrigin('http://[::1]:6769/').toString(),
      'http://[::1]:6769/',
    );
    for (final value in [
      'http://localhost.example.test',
      'http://192.168.1.10',
      'https://user@example.test',
      'https://@example.test',
      'https://example.test/api',
      'https://example.test/?x=y',
      'https://example.test/#a',
      'https://example.test:0',
      r'https://example.test\evil',
    ]) {
      expect(
        () => normalizeCloudOrigin(value),
        throwsFormatException,
        reason: value,
      );
    }
  });

  test(
    'Saved origin applies on next load; invalid edit preserves it',
    () async {
      final settings = CloudServerSettings(store: _Memory());
      final first = await settings.load();
      await settings.save('https://private.example.test:8443');
      expect(
        (await settings.load()).baseUri.toString(),
        'https://private.example.test:8443/',
      );
      expect(first.baseUri.toString(), AleraCloudConfiguration.defaultBaseUrl);
      await expectLater(
        settings.save('http://private.example.test'),
        throwsFormatException,
      );
      expect(
        (await settings.load()).baseUri.toString(),
        'https://private.example.test:8443/',
      );
      await settings.reset();
      expect((await settings.load()).baseUri, first.baseUri);
    },
  );

  test('Origin namespaces isolate same account and E2E key, preserve installation ID and legacy storage', () async {
    final raw = _Memory();
    final a = OriginSecureValueStore(Uri.parse('https://a.test/'), store: raw);
    final b = OriginSecureValueStore(Uri.parse('https://b.test/'), store: raw);
    final legacy = LocalCloudAccountRepository(store: raw);
    await legacy.saveSession(_session('https://legacy.test/'));
    final accountA = LocalCloudAccountRepository(store: a);
    final accountB = LocalCloudAccountRepository(store: b);
    expect(await accountA.loadSessions(), isEmpty);
    expect(await accountB.loadSessions(), isEmpty);
    await accountA.saveSession(_session('https://a.test/'));
    await accountB.saveSession(_session('https://b.test/'));
    expect(
      (await accountA.loadSessions()).single.cloudOrigin,
      'https://a.test/',
    );
    expect(
      (await accountB.loadSessions()).single.cloudOrigin,
      'https://b.test/',
    );
    expect(
      await accountA.getOrCreateInstallationId(),
      await accountB.getOrCreateInstallationId(),
    );
    final keysA = LocalCloudRelayIdentityRepository(store: a);
    final keysB = LocalCloudRelayIdentityRepository(store: b);
    final keyA = await keysA.getOrCreatePrivateKey('same-account');
    final keyB = await keysB.getOrCreatePrivateKey('same-account');
    expect(keyA, isNot(keyB));
    expect(await keysA.getOrCreatePrivateKey('same-account'), keyA);
    await accountB.removeSession('same-account');
    expect(await accountB.loadSessions(), isEmpty);
    expect(await accountA.loadSessions(), hasLength(1));
    expect(
      (await legacy.loadSessions()).single.cloudOrigin,
      'https://legacy.test/',
    );
  });

  test(
    'Wrong-origin access and refresh tokens never enter the transport',
    () async {
      var requests = 0;
      final api = HttpAleraCloudApi(
        configuration: AleraCloudConfiguration(
          baseUri: Uri.parse('https://b.test/'),
        ),
        client: MockClient((request) async {
          requests++;
          return http.Response('{}', 200);
        }),
      );
      final old = _session('https://a.test/');
      for (final operation in <Future<Object?> Function()>[
        () => api.refreshSession(old),
        () => api.revokeSession(old),
        () => api.discoverRuntimes(old),
        () => api.accountStatus(old),
        () => api.requestRelayGrant(session: old, runtimeId: 'runtime'),
        () => api.refreshSession(_session(null)),
      ]) {
        await expectLater(operation(), throwsA(isA<AleraCloudException>()));
      }
      expect(requests, 0);
      api.close();
    },
  );

  test('Redirect is disabled even for refresh and private relay target must match origin', () async {
    var requests = 0;
    final api = HttpAleraCloudApi(
      configuration: AleraCloudConfiguration(
        baseUri: Uri.parse('https://a.test/'),
      ),
      client: MockClient((request) async {
        requests++;
        expect(request.followRedirects, false);
        if (request.url.path.endsWith('refresh')) {
          return http.Response(
            '',
            307,
            headers: {'location': 'https://b.test/token'},
          );
        }
        return http.Response(
          jsonEncode({
            'grant': 'fixture',
            'relayUrl': 'wss://b.test/v1/relay/runtime',
            'expiresIn': 120,
            'accountId': 'same-account',
            'runtimeId': 'runtime',
            'clientId': 'phone',
            'clientKind': 'mobile',
            'clientKeyVersion': 1,
            'clientPublicKey': 'fixture',
            'runtimePublicKey': 'fixture',
          }),
          200,
        );
      }),
    );
    final session = _session('https://a.test/');
    await expectLater(
      api.refreshSession(session),
      throwsA(isA<AleraCloudException>()),
    );
    await expectLater(
      api.requestRelayGrant(session: session, runtimeId: 'runtime'),
      throwsA(isA<AleraCloudException>()),
    );
    expect(requests, 2);
    api.close();
  });

  testWidgets(
    'Cloud Server dialog saves valid URL and leaves active configuration unchanged',
    (tester) async {
      final settings = CloudServerSettings(store: _Memory());
      final active = await settings.load();
      await tester.pumpWidget(
        MaterialApp(
          home: Builder(
            builder: (context) => Scaffold(
              body: TextButton(
                onPressed: () => showDialog<bool>(
                  context: context,
                  builder: (_) =>
                      CloudServerDialog(active: active, settings: settings),
                ),
                child: const Text('Open'),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('Open'));
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextField), 'http://remote.test');
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      expect(find.textContaining('HTTPS is required'), findsOneWidget);
      await tester.enterText(find.byType(TextField), 'https://private.test');
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      expect(find.byType(CloudServerDialog), findsNothing);
      expect(
        (await settings.load()).baseUri.toString(),
        'https://private.test/',
      );
      expect(active.baseUri.toString(), AleraCloudConfiguration.defaultBaseUrl);
    },
  );
}

CloudAccountSession _session(String? origin) => CloudAccountSession(
  account: const CloudAccountProfile(
    id: 'same-account',
    email: 'fixture@example.test',
  ),
  accessToken: 'fixture-access',
  refreshToken: 'fixture-refresh',
  accessTokenExpiresAt: DateTime.utc(2027),
  cloudOrigin: origin,
);

class _Memory implements SecureValueStore {
  final values = <String, String>{};
  @override
  Future<String?> read(String key) async => values[key];
  @override
  Future<void> write(String key, String value) async {
    values[key] = value;
  }

  @override
  Future<void> delete(String key) async {
    values.remove(key);
  }
}
