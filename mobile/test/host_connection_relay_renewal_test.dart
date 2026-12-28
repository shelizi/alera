import 'dart:async';
import 'dart:io';

import 'package:alera_mobile/src/app/lifecycle/app_lifecycle_controller.dart';
import 'package:alera_mobile/src/app/lifecycle/network_path_changes.dart';
import 'package:alera_mobile/src/features/accounts/application/cloud_account_providers.dart';
import 'package:alera_mobile/src/features/accounts/domain/cloud_account_session.dart';
import 'package:alera_mobile/src/features/accounts/infra/alera_cloud_api.dart';
import 'package:alera_mobile/src/features/hosts/application/host_providers.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_health.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/controlled_app_lifecycle.dart';
import 'support/direct_runtime_gateway.dart';
import 'support/memory_cloud_account_repository.dart';
import 'support/memory_host_repository.dart';
import 'support/relay_runtime_gateway.dart';

const _host = 'runtime-1';
final _provider = hostConnectionControllerProvider(_host);

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test(
    'Relay renewal honors Retry-After without reconnecting a valid socket',
    () async {
      final failure = Completer<void>();
      final fixture = await _Fixture.start(
        initialGrantSeconds: 31,
        onGrant: (attempt) {
          if (attempt != 2) return null;
          failure.complete();
          return const AleraCloudException(
            'busy',
            statusCode: 429,
            retryAfter: Duration(seconds: 4),
          );
        },
      );
      final original = await fixture.container.read(_provider.future);
      await failure.future.timeout(const Duration(seconds: 5));
      final cooldown = Stopwatch()..start();
      await Future<void>.delayed(const Duration(milliseconds: 2500));
      expect(fixture.relay.grantCalls, 2);
      expect(original.isConnectionUsable, isTrue);
      expect(fixture.gateway.renewalOrder, isEmpty);
      expect(fixture.container.read(_provider).requireValue, same(original));
      await _until(() => fixture.gateway.renewalOrder.length == 2);
      expect(
        cooldown.elapsed,
        greaterThanOrEqualTo(const Duration(milliseconds: 3900)),
      );
      expect(fixture.gateway.renewalOrder, ['runtime', 'edge']);
      expect(fixture.relay.grantCalls, 3);
      expect(fixture.gateway.sockets, hasLength(1));
      expect(fixture.gateway.hellos, hasLength(1));
      expect(fixture.container.read(_provider).requireValue, same(original));
      expect(original.isConnectionUsable, isTrue);
    },
  );

  test('Expiry during rate limit does not request a fresh grant before the deadline', () async {
    final failed = Completer<void>();
    final fixture = await _Fixture.start(
      initialGrantSeconds: 5,
      onGrant: (attempt) {
        if (attempt != 2) return null;
        failed.complete();
        return const AleraCloudException(
          'busy',
          statusCode: 429,
          retryAfter: Duration(seconds: 8),
        );
      },
    );
    final original = await fixture.container.read(_provider.future);
    await failed.future.timeout(const Duration(seconds: 4));
    final elapsed = Stopwatch()..start();
    await _until(() => !original.isConnectionUsable);
    await _until(
      () => fixture.container.read(_provider).error is AleraCloudException,
    );
    expect(fixture.relay.grantCalls, 2);
    expect(fixture.gateway.sockets, hasLength(1));
    final controller = fixture.container.read(_provider.notifier);
    fixture.lifecycle.setLifecycleState(AppLifecycleState.paused);
    fixture.paths.add(const NetworkPathChange(available: false));
    fixture.lifecycle.setLifecycleState(AppLifecycleState.resumed);
    fixture.paths.add(const NetworkPathChange(available: true));
    await Future.wait(List.generate(10, (_) => controller.reconnectNow()));
    await Future<void>.delayed(const Duration(milliseconds: 400));
    expect(fixture.relay.grantCalls, 2);
    await _until(() {
      final client = fixture.container.read(_provider).asData?.value;
      return client != null &&
          !identical(client, original) &&
          client.isConnectionUsable;
    });
    expect(
      elapsed.elapsed,
      greaterThanOrEqualTo(const Duration(milliseconds: 7900)),
    );
    expect(fixture.relay.grantCalls, 3);
    expect(fixture.gateway.hellos, hasLength(2));
    expect(fixture.gateway.sockets, hasLength(2));
    expect(fixture.gateway.renewalOrder, isEmpty);
    final health = hostConnectionHealthControllerProvider(_host);
    await _until(
      () => fixture.container.read(health).diagnostics.recovered == 1,
    );
    final metrics = fixture.container.read(health).diagnostics;
    expect(metrics.outages, 1);
    expect(metrics.recoveryAttempts, greaterThanOrEqualTo(2));
    expect(metrics.unsuccessfulAttempts, greaterThanOrEqualTo(1));
    expect(metrics.lastRecovery, isNotNull);
    expect(metrics.recovering, isFalse);
  }, timeout: const Timeout(Duration(seconds: 35)));

  test('A direct route can recover during Relay cooldown', () async {
    final failed = Completer<void>();
    final fixture = await _Fixture.start(
      initialGrantSeconds: 31,
      onGrant: (attempt) {
        if (attempt != 2) return null;
        failed.complete();
        return const AleraCloudException(
          'busy',
          statusCode: 429,
          retryAfter: Duration(seconds: 60),
        );
      },
    );
    final original = await fixture.container.read(_provider.future);
    await failed.future.timeout(const Duration(seconds: 5));
    final direct = await DirectRuntimeGateway.start(
      port: fixture.directPort,
      response: (_, _) => {},
    );
    addTearDown(direct.dispose);
    await fixture.gateway.closeSocket(0);
    await _until(
      () =>
          fixture.container.read(_provider).asData?.value.transport == 'direct',
    );
    expect(
      fixture.container.read(_provider).requireValue.isConnectionUsable,
      isTrue,
    );
    expect(original.isConnectionUsable, isFalse);
    expect(fixture.relay.grantCalls, 2);
    expect(direct.sockets, hasLength(1));
  });

  test(
    'A rejected renewal ends that connection and a new one is opened',
    () async {
      final fixture = await _Fixture.start(
        initialGrantSeconds: 31,
        onGrant: (attempt) => attempt == 2
            ? const AleraCloudException('runtime unavailable', statusCode: 404)
            : null,
      );
      final original = await fixture.container.read(_provider.future);
      await _until(() {
        final state = fixture.container.read(_provider);
        return !identical(state.value, original) &&
            state is AsyncData &&
            !state.isLoading;
      });
      expect(original.isConnectionUsable, isFalse);
      expect(fixture.relay.grantCalls, 3);
      expect(fixture.gateway.sockets, hasLength(2));
      expect(fixture.gateway.renewalOrder, isEmpty);
    },
  );
}

final class _Fixture {
  _Fixture(
    this.container,
    this.gateway,
    this.relay,
    this.lifecycle,
    this.paths,
    this.directPort,
  );
  final ProviderContainer container;
  final RelayRuntimeGateway gateway;
  final RelayCloudFixture relay;
  final ControlledAppLifecycle lifecycle;
  final StreamController<NetworkPathChange?> paths;
  final int directPort;

  static Future<_Fixture> start({
    required int initialGrantSeconds,
    required Object? Function(int) onGrant,
  }) async {
    final gateway = await RelayRuntimeGateway.start(supportsRenewal: true);
    addTearDown(gateway.dispose);
    final relay = RelayCloudFixture(
      gateway,
      initialGrantSeconds: initialGrantSeconds,
      subsequentGrantSeconds: 120,
      grantFailure: onGrant,
    );
    final socket = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final port = socket.port;
    await socket.close(force: true);
    final repository = MemoryHostRepository();
    await repository.savePairedHost(
      PairedHostProfile(
        id: _host,
        runtimeId: _host,
        displayName: 'Relay Host',
        endpoint: 'ws://127.0.0.1:$port',
        deviceId: 'device-1',
        pairedAt: DateTime.now().toUtc(),
      ),
      'token',
    );
    final lifecycle = ControlledAppLifecycle(AppLifecycleState.resumed);
    final paths = StreamController<NetworkPathChange?>.broadcast();
    addTearDown(paths.close);
    final container = ProviderContainer(
      overrides: [
        hostRepositoryProvider.overrideWithValue(repository),
        cloudAccountRepositoryProvider.overrideWithValue(
          MemoryCloudAccountRepository([
            CloudAccountSession(
              account: const CloudAccountProfile(
                id: 'account-1',
                email: 'test@example.com',
              ),
              accessToken: 'access',
              refreshToken: 'refresh',
              accessTokenExpiresAt: DateTime.now().toUtc().add(
                const Duration(hours: 1),
              ),
            ),
          ]),
        ),
        cloudRelayIdentityRepositoryProvider.overrideWithValue(relay),
        aleraRelayCloudApiProvider.overrideWithValue(relay),
        appLifecycleControllerProvider.overrideWith(() => lifecycle),
        networkPathChangesProvider.overrideWith((ref) => paths.stream),
      ],
    );
    addTearDown(container.dispose);
    final listener = container.listen<AsyncValue<MobileRuntimeClient>>(
      _provider,
      (_, _) {},
    );
    addTearDown(listener.close);
    return _Fixture(container, gateway, relay, lifecycle, paths, port);
  }
}

Future<void> _until(bool Function() condition) async {
  final deadline = DateTime.now().add(const Duration(seconds: 15));
  while (!condition()) {
    if (DateTime.now().isAfter(deadline)) {
      throw TimeoutException('Condition was not reached');
    }
    await Future<void>.delayed(const Duration(milliseconds: 10));
  }
}
