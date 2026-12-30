import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/app/lifecycle/app_lifecycle_controller.dart';
import 'package:alera_mobile/src/features/accounts/application/cloud_account_providers.dart';
import 'package:alera_mobile/src/features/accounts/domain/cloud_account_session.dart';
import 'package:alera_mobile/src/features/accounts/infra/alera_cloud_api.dart';
import 'package:alera_mobile/src/features/hosts/application/host_providers.dart';
import 'package:alera_mobile/src/features/hosts/application/paired_hosts_controller.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_reachability.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/controlled_app_lifecycle.dart';
import 'support/direct_runtime_gateway.dart';
import 'support/interruptible_network.dart';
import 'support/lan_test_certificate.dart';
import 'support/memory_cloud_account_repository.dart';
import 'support/memory_host_repository.dart';
import 'support/relay_runtime_gateway.dart';

final _provider = hostConnectionControllerProvider('runtime-1');

/// The connection comes back by itself. Nothing in these tests presses Retry,
/// reopens a page or starts the app again.
void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  SecurityContext.defaultContext.setTrustedCertificatesBytes(
    utf8.encode(lanTestCertificate),
  );

  test('A TLS handshake cut by the network is tried again', () async {
    final gateway = await _gateway(secure: true);
    final network = await _network(gateway);
    final container = await _container('wss://127.0.0.1:${network.port}');
    final original = await container.read(_provider.future);
    network.condition = .cutsNewConnections;
    final before = network.attempts;
    await gateway.closeSocket(0);
    await _until(() => network.attempts >= before + 2);
    network.condition = .open;
    await _until(() => _isReady(container, isNot(same(original))));
  });

  test('A tunnel that went silent is replaced once it carries data', () async {
    final gateway = await _gateway();
    final network = await _network(gateway);
    final container = await _container('ws://127.0.0.1:${network.port}');
    final original = await container.read(_provider.future);
    network.condition = .silent;
    // Two unanswered checks retire the connection.
    await _until(() => !original.isConnectionUsable);
    await _until(() => network.attempts >= 2);
    network.condition = .open;
    await _until(() => _isReady(container, isNot(same(original))));
  });

  test('A refused relay does not end the search for the direct path', () async {
    final port = await _unusedPort();
    final relayGateway = await RelayRuntimeGateway.start();
    addTearDown(relayGateway.dispose);
    final relay = RelayCloudFixture(
      relayGateway,
      grantFailure: (_) =>
          const AleraCloudException('not allowed', statusCode: 403),
    );
    final container = await _container('ws://127.0.0.1:$port', relay: relay);
    await expectLater(container.read(_provider.future), throwsA(anything));
    await _until(() => relay.grantCalls >= 1);
    await _gateway(port: port);
    await _until(() => _isReady(container, anything));
    expect(container.read(_provider).requireValue.transport, 'direct');
  });

  test('A connection the other side ended is opened again', () async {
    final gateway = await _gateway();
    final container = await _container(gateway.endpoint);
    final original = await container.read(_provider.future);
    // A proxy or a Host that restarts may close with any code.
    await gateway.sockets.first.close(WebSocketStatus.policyViolation);
    await _until(
      () => _isReady(container, isNot(same(original))),
      within: const Duration(seconds: 3),
    );
  });

  group('A Host that refuses for a while', () {
    test('is asked again later', () async {
      var refusals = 0;
      final gateway = await _gateway(refuse: () => refusals++ < 1);
      final container = await _container(gateway.endpoint);
      await expectLater(
        container.read(_provider.future),
        throwsA(isA<StateError>()),
      );
      await _until(() => _isReady(container, anything));
      expect(gateway.sockets, hasLength(2));
    });

    test('is asked at once when the app comes back', () async {
      var refused = true;
      final gateway = await _gateway(refuse: () => refused);
      final lifecycle = ControlledAppLifecycle(AppLifecycleState.resumed);
      final container = await _container(
        gateway.endpoint,
        lifecycle: lifecycle,
      );
      await expectLater(
        container.read(_provider.future),
        throwsA(isA<StateError>()),
      );
      refused = false;
      lifecycle.setLifecycleState(AppLifecycleState.paused);
      lifecycle.setLifecycleState(AppLifecycleState.resumed);
      await _until(
        () => _isReady(container, anything),
        within: const Duration(seconds: 2),
      );
    });
  });

  group('A connection replaced by a newer one of the same phone', () {
    test('stays away until someone returns to it or retries', () async {
      final relayGateway = await RelayRuntimeGateway.start(
        keepsOnlyNewest: true,
      );
      addTearDown(relayGateway.dispose);
      final endpoint = 'ws://127.0.0.1:${await _unusedPort()}';
      final lifecycle = ControlledAppLifecycle(AppLifecycleState.resumed);
      final older = await _container(
        endpoint,
        relay: RelayCloudFixture(relayGateway),
        lifecycle: lifecycle,
        timing: const HostConnectionTiming(retryDelay: _shortRetryDelay),
      );
      await older.read(_provider.future);
      final newer = await _container(
        endpoint,
        relay: RelayCloudFixture(relayGateway),
      );
      await newer.read(_provider.future);
      await _until(
        () => older.read(_provider).error is RuntimeConnectionReplaced,
      );
      // Longer than the injected retry delay, so an accidental retry is visible.
      await Future<void>.delayed(const Duration(milliseconds: 100));
      expect(relayGateway.sockets, hasLength(2));
      expect(_isReady(newer, anything), isTrue);

      lifecycle.setLifecycleState(AppLifecycleState.paused);
      lifecycle.setLifecycleState(AppLifecycleState.resumed);
      await _until(() => _isReady(older, anything));
      await _until(
        () => newer.read(_provider).error is RuntimeConnectionReplaced,
      );

      await newer.read(_provider.notifier).reconnectNow();
      expect(_isReady(newer, anything), isTrue);
      expect(relayGateway.sockets, hasLength(4));
    });

    test('is not tried again when that happens while opening', () async {
      late final RelayRuntimeGateway relayGateway;
      relayGateway = await RelayRuntimeGateway.start(
        onRequest: (type, _) {
          if (type == 'mobile.hello') {
            unawaited(relayGateway.sockets.last.close(4001));
          }
          return null;
        },
      );
      addTearDown(relayGateway.dispose);
      final container = await _container(
        'ws://127.0.0.1:${await _unusedPort()}',
        relay: RelayCloudFixture(relayGateway),
        timing: const HostConnectionTiming(retryDelay: _shortRetryDelay),
      );
      await expectLater(
        container.read(_provider.future),
        throwsA(isA<RuntimeConnectionReplaced>()),
      );
      await Future<void>.delayed(const Duration(milliseconds: 100));
      expect(relayGateway.sockets, hasLength(1));
    });
  });

  test('A failed discovery is repeated when the relay is needed', () async {
    final relayGateway = await RelayRuntimeGateway.start();
    addTearDown(relayGateway.dispose);
    var reachable = false;
    final relay = RelayCloudFixture(
      relayGateway,
      discoveryFailure: () =>
          reachable ? null : const SocketException('Network is unreachable'),
    );
    final port = await _unusedPort();
    final container = await _container('ws://127.0.0.1:$port', relay: relay);
    await expectLater(container.read(_provider.future), throwsA(anything));
    reachable = true;
    await _until(() => _isReady(container, anything));
    expect(container.read(_provider).requireValue.transport, 'relay');
  });
}

bool _isReady(ProviderContainer container, Object? client) {
  final state = container.read(_provider);
  return !state.isLoading &&
      !state.hasError &&
      state.hasValue &&
      state.requireValue.isConnectionUsable &&
      wrapMatcher(client).matches(state.requireValue, {});
}

Future<DirectRuntimeGateway> _gateway({
  int port = 0,
  bool secure = false,
  bool Function()? refuse,
}) async {
  final gateway = await DirectRuntimeGateway.start(
    port: port,
    context: secure
        ? (SecurityContext()
            ..useCertificateChainBytes(utf8.encode(lanTestCertificate))
            ..usePrivateKeyBytes(utf8.encode(lanTestKey)))
        : null,
    refuse: (request) =>
        request['type'] == 'mobile.hello' && (refuse?.call() ?? false),
    response: (_, _) => <String, Object?>{},
  );
  addTearDown(gateway.dispose);
  return gateway;
}

Future<InterruptibleNetwork> _network(DirectRuntimeGateway gateway) async {
  final network = await InterruptibleNetwork.start(target: gateway.port);
  addTearDown(network.dispose);
  return network;
}

Future<ProviderContainer> _container(
  String endpoint, {
  RelayCloudFixture? relay,
  ControlledAppLifecycle? lifecycle,
  HostConnectionTiming? timing,
}) async {
  final repository = MemoryHostRepository();
  await repository.savePairedHost(
    PairedHostProfile(
      id: 'runtime-1',
      displayName: 'Alera Host',
      endpoint: endpoint,
      runtimeId: 'runtime-1',
      deviceId: 'device-1',
      pairedAt: DateTime.now().toUtc(),
    ),
    'test-token',
  );
  final container = ProviderContainer(
    overrides: [
      hostRepositoryProvider.overrideWithValue(repository),
      cloudAccountRepositoryProvider.overrideWithValue(
        MemoryCloudAccountRepository([
          if (relay != null)
            CloudAccountSession(
              account: const CloudAccountProfile(
                id: 'account-1',
                email: 'owner@example.com',
              ),
              accessToken: 'access',
              refreshToken: 'refresh',
              accessTokenExpiresAt: DateTime.now().toUtc().add(
                const Duration(hours: 1),
              ),
            ),
        ]),
      ),
      if (relay != null) ...[
        cloudRelayIdentityRepositoryProvider.overrideWithValue(relay),
        aleraRelayCloudApiProvider.overrideWithValue(relay),
      ],
      appLifecycleControllerProvider.overrideWith(
        () => lifecycle ?? ControlledAppLifecycle(AppLifecycleState.resumed),
      ),
      hostConnectionControllerProvider('runtime-1').overrideWith(
        () => HostConnectionController(
          timing:
              timing ??
              const HostConnectionTiming(
                probeInterval: Duration(milliseconds: 200),
              ),
        ),
      ),
    ],
  );
  addTearDown(container.dispose);
  final listener = container.listen(_provider, (_, _) {});
  addTearDown(listener.close);
  // The list of Hosts stays open below every other page.
  final hosts = container.listen(availableHostsProvider, (_, _) {});
  addTearDown(hosts.close);
  return container;
}

Duration _shortRetryDelay(int attempt, Object failure, bool immediate) =>
    Duration(milliseconds: 20 + attempt);

Future<int> _unusedPort() async {
  final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
  final port = server.port;
  await server.close(force: true);
  return port;
}

Future<void> _until(
  bool Function() condition, {
  Duration within = const Duration(seconds: 15),
}) async {
  final deadline = DateTime.now().add(within);
  while (!condition()) {
    if (DateTime.now().isAfter(deadline)) {
      throw TimeoutException('Condition was not reached.');
    }
    await Future<void>.delayed(const Duration(milliseconds: 10));
  }
}
