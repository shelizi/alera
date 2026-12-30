import 'dart:async';
import 'dart:io';

import 'package:alera_mobile/src/app/lifecycle/app_lifecycle_controller.dart';
import 'package:alera_mobile/src/app/lifecycle/network_path_changes.dart';
import 'package:alera_mobile/src/features/accounts/application/cloud_account_providers.dart';
import 'package:alera_mobile/src/features/accounts/domain/cloud_account_session.dart';
import 'package:alera_mobile/src/features/hosts/application/host_providers.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/controlled_app_lifecycle.dart';
import 'support/direct_runtime_gateway.dart';
import 'support/memory_cloud_account_repository.dart';
import 'support/memory_host_repository.dart';
import 'support/relay_runtime_gateway.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('Synchronous loading listeners join one reconnect attempt', () async {
    final gateway = await DirectRuntimeGateway.start(response: (_, _) => {});
    addTearDown(gateway.dispose);
    final fixture = await _Fixture.start({'runtime-1': gateway.endpoint});
    final provider = hostConnectionControllerProvider('runtime-1');
    final original = await fixture.container.read(provider.future);
    final controller = fixture.container.read(provider.notifier);
    Future<void>? reentrant;
    var loadingCount = 0;
    final sub = fixture.container.listen(provider, (_, next) {
      if (next.isLoading) {
        loadingCount++;
        if (loadingCount == 1) reentrant = controller.reconnectNow();
      }
    });
    addTearDown(sub.close);
    final first = controller.reconnectNow();
    expect(reentrant, same(first));
    await first;
    expect(loadingCount, 1);
    expect(gateway.sockets, hasLength(2));
    expect(original.isConnectionUsable, isFalse);
    expect(
      fixture.container.read(provider).requireValue.isConnectionUsable,
      isTrue,
    );
  });

  test('Repeated real socket drops preserve Host isolation and retire streams', () async {
    final a = await DirectRuntimeGateway.start(
      response: (request, _) => request['type'] == 'stress.pending' ? null : {},
    );
    addTearDown(a.dispose);
    final b = await DirectRuntimeGateway.start(response: (_, _) => {});
    addTearDown(b.dispose);
    final fixture = await _Fixture.start({
      'host-a': a.endpoint,
      'host-b': b.endpoint,
    });
    final ap = hostConnectionControllerProvider('host-a');
    final bp = hostConnectionControllerProvider('host-b');
    final stable = await fixture.container.read(bp.future);
    var current = await fixture.container.read(ap.future);
    final retired = <MobileRuntimeClient>[];
    final ended = <Future<void>>[];
    for (var round = 0; round < 4; round++) {
      final old = current;
      retired.add(old);
      ended.add(old.events.drain<void>());
      ended.add(old.terminalOutput.drain<void>());
      ended.add(old.connectionFailures.drain<void>());
      final rejected = expectLater(
        old.request('stress.pending', const <String, Object?>{}),
        throwsA(anything),
      );
      await _until(() => old.debugPendingRequestCount > 0);
      await a.closeSocket(round);
      await rejected;
      await Future.wait(
        List.generate(12, (_) async {
          try {
            await fixture.container.read(ap.notifier).requireUsableClient();
          } on Object {
            // Recovery can be in backoff; callers are not manual retry actions.
          }
        }),
      );
      await _until(() {
        final value = fixture.container.read(ap).asData?.value;
        return value != null &&
            value.isConnectionUsable &&
            !identical(value, old);
      });
      current = fixture.container.read(ap).requireValue;
      expect(a.sockets, hasLength(round + 2));
      expect(old.isConnectionUsable, isFalse);
      expect(old.debugPendingRequestCount, 0);
      expect(fixture.container.read(bp).requireValue, same(stable));
      expect(b.sockets, hasLength(1));
    }
    await Future.wait(ended).timeout(const Duration(seconds: 5));
    expect(retired.every((client) => !client.isConnectionUsable), isTrue);
    expect(a.requests.where((r) => r['type'] == 'mobile.hello'), hasLength(5));
    expect(b.requests.where((r) => r['type'] == 'mobile.hello'), hasLength(1));
    fixture.subscriptions['host-a']!.close();
    await a.waitForSocketClose(4).timeout(const Duration(seconds: 5));
    final requests = a.requests.length;
    fixture.lifecycle.setLifecycleState(AppLifecycleState.paused);
    fixture.lifecycle.setLifecycleState(AppLifecycleState.resumed);
    fixture.paths.add(const NetworkPathChange(available: true));
    await Future<void>.delayed(const Duration(milliseconds: 800));
    expect(a.requests, hasLength(requests));
    expect(a.sockets, hasLength(5));
    expect(fixture.container.read(bp).requireValue, same(stable));
    expect(b.sockets, hasLength(1));
    expect(stable.isConnectionUsable, isTrue);
  }, timeout: const Timeout(Duration(seconds: 60)));

  test('Sustained heartbeat traffic retains one live socket and stops on disposal', () async {
    final gateway = await DirectRuntimeGateway.start(response: (_, _) => {});
    addTearDown(gateway.dispose);
    final fixture = await _Fixture.start(
      {'runtime-1': gateway.endpoint},
      timing: const HostConnectionTiming(
        probeInterval: Duration(milliseconds: 5),
        stableConnectionDuration: Duration(milliseconds: 300),
      ),
    );
    final provider = hostConnectionControllerProvider('runtime-1');
    final original = await fixture.container.read(provider.future);
    final elapsed = Stopwatch()..start();
    await Future<void>.delayed(const Duration(seconds: 3));
    final probes = gateway.requests
        .where((request) => request['type'] == 'mobile.status.get')
        .length;
    expect(elapsed.elapsed, greaterThanOrEqualTo(const Duration(seconds: 3)));
    expect(probes, greaterThanOrEqualTo(150));
    expect(gateway.sockets, hasLength(1));
    expect(
      gateway.requests.where((request) => request['type'] == 'mobile.hello'),
      hasLength(1),
    );
    expect(fixture.container.read(provider).requireValue, same(original));
    fixture.subscriptions['runtime-1']!.close();
    await gateway.waitForSocketClose(0).timeout(const Duration(seconds: 5));
    final requests = gateway.requests.length;
    await Future<void>.delayed(const Duration(milliseconds: 100));
    expect(gateway.requests, hasLength(requests));
    expect(original.debugPendingRequestCount, 0);
    expect(original.isConnectionUsable, isFalse);
    debugPrint(
      'Heartbeat soak: $probes status requests in ${elapsed.elapsedMilliseconds} ms',
    );
  }, timeout: const Timeout(Duration(seconds: 50)));

  test('Encrypted relay half-open recovery closes old socket and authenticates once', () async {
    final gateway = await RelayRuntimeGateway.start(
      ignoreStatusOnFirstConnection: true,
    );
    addTearDown(gateway.dispose);
    final relay = RelayCloudFixture(gateway);
    final direct = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final port = direct.port;
    await direct.close(force: true);
    final fixture = await _Fixture.start({
      'runtime-1': 'ws://127.0.0.1:$port',
    }, relay: relay);
    final provider = hostConnectionControllerProvider('runtime-1');
    final original = await fixture.container.read(provider.future);
    expect(original.transport, 'relay');
    final oldEnded = original.connectionFailures.drain<void>();
    await _until(() => gateway.ignoredStatusRequests == 1);
    expect(gateway.sockets, hasLength(1));
    expect(original.isConnectionUsable, isTrue);
    fixture.paths.add(const NetworkPathChange(available: true));
    fixture.paths.add(const NetworkPathChange(available: true));
    await _until(() {
      final replacement = fixture.container.read(provider).asData?.value;
      return replacement != null &&
          replacement.isConnectionUsable &&
          !identical(replacement, original);
    });
    await oldEnded.timeout(const Duration(seconds: 5));
    await gateway.waitForSocketClose(0).timeout(const Duration(seconds: 5));
    final replacement = fixture.container.read(provider).requireValue;
    expect(replacement.transport, 'relay');
    expect(original.debugPendingRequestCount, 0);
    expect(gateway.ignoredStatusRequests, 2);
    expect(gateway.sockets, hasLength(2));
    expect(gateway.hellos, hasLength(2));
    expect(relay.grantCalls, 2);
    expect(relay.registrationCalls, 1);
    await Future<void>.delayed(const Duration(milliseconds: 400));
    expect(fixture.container.read(provider).requireValue, same(replacement));
    expect(gateway.sockets, hasLength(2));
  }, timeout: const Timeout(Duration(seconds: 45)));
}

final class _Fixture {
  _Fixture(this.container, this.lifecycle, this.paths, this.subscriptions);
  final ProviderContainer container;
  final ControlledAppLifecycle lifecycle;
  final StreamController<NetworkPathChange?> paths;
  final Map<String, ProviderSubscription<AsyncValue<MobileRuntimeClient>>>
  subscriptions;

  static Future<_Fixture> start(
    Map<String, String> endpoints, {
    RelayCloudFixture? relay,
    HostConnectionTiming? timing,
  }) async {
    final repository = MemoryHostRepository();
    for (final entry in endpoints.entries) {
      await repository.savePairedHost(
        PairedHostProfile(
          id: entry.key,
          runtimeId: entry.key,
          displayName: entry.key,
          endpoint: entry.value,
          deviceId: 'device-${entry.key}',
          pairedAt: DateTime.now().toUtc(),
        ),
        'test-token',
      );
    }
    final lifecycle = ControlledAppLifecycle(AppLifecycleState.resumed);
    final paths = StreamController<NetworkPathChange?>.broadcast();
    addTearDown(paths.close);
    final connectionTiming =
        timing ??
        const HostConnectionTiming(probeInterval: Duration(milliseconds: 100));
    final container = ProviderContainer(
      overrides: [
        hostRepositoryProvider.overrideWithValue(repository),
        cloudAccountRepositoryProvider.overrideWithValue(
          MemoryCloudAccountRepository([
            if (relay != null)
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
        if (relay != null) ...[
          cloudRelayIdentityRepositoryProvider.overrideWithValue(relay),
          aleraRelayCloudApiProvider.overrideWithValue(relay),
        ],
        appLifecycleControllerProvider.overrideWith(() => lifecycle),
        networkPathChangesProvider.overrideWith((ref) => paths.stream),
        for (final hostId in endpoints.keys)
          hostConnectionControllerProvider(hostId).overrideWith(
            () => HostConnectionController(timing: connectionTiming),
          ),
      ],
    );
    addTearDown(container.dispose);
    final subscriptions = {
      for (final id in endpoints.keys)
        id: container.listen(hostConnectionControllerProvider(id), (_, _) {}),
    };
    for (final sub in subscriptions.values) {
      addTearDown(sub.close);
    }
    return _Fixture(container, lifecycle, paths, subscriptions);
  }
}

Future<void> _until(bool Function() condition) async {
  final deadline = DateTime.now().add(const Duration(seconds: 22));
  while (!condition()) {
    if (DateTime.now().isAfter(deadline)) {
      throw TimeoutException('Condition was not reached.');
    }
    await Future<void>.delayed(const Duration(milliseconds: 10));
  }
}
