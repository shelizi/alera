import 'dart:async';

import 'package:alera_mobile/src/app/lifecycle/app_lifecycle_controller.dart';
import 'package:alera_mobile/src/app/lifecycle/network_path_changes.dart';
import 'package:alera_mobile/src/features/accounts/application/cloud_account_providers.dart';
import 'package:alera_mobile/src/features/hosts/application/host_providers.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/controlled_app_lifecycle.dart';
import 'support/direct_runtime_gateway.dart';
import 'support/memory_cloud_account_repository.dart';
import 'support/memory_host_repository.dart';

const _host = 'network-path-host';
final _provider = hostConnectionControllerProvider(_host);

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test(
    'A burst of healthy route changes probes once without reconnecting',
    () async {
      final fixture = await _Fixture.start();
      final original = await fixture.container.read(_provider.future);
      fixture.signal(true);
      await _delay(50);
      fixture.signal(false);
      fixture.signal(true);
      await _delay(50);
      fixture.signal(true);
      await _until(() => fixture.probes == 1);
      await _delay(450);
      expect(fixture.probes, 1);
      expect(fixture.gateway.sockets, hasLength(1));
      expect(fixture.container.read(_provider).requireValue, same(original));
    },
  );

  test(
    'Route restoration detects a silent socket before its heartbeat',
    () async {
      final fixture = await _Fixture.start(ignoreFirstProbes: true);
      final original = await fixture.container.read(_provider.future);
      fixture.signal(false);
      await _delay(450);
      expect(fixture.probes, 0);
      fixture.signal(true);
      await _until(() => fixture.probes == 1);
      expect(original.isConnectionUsable, isTrue);
      expect(fixture.gateway.sockets, hasLength(1));
      await _until(() {
        final state = fixture.container.read(_provider);
        return !state.isLoading &&
            state.hasValue &&
            !identical(state.requireValue, original);
      });
      expect(fixture.gateway.sockets, hasLength(2));
      expect(original.isConnectionUsable, isFalse);
      expect(
        fixture.container.read(_provider).requireValue.isConnectionUsable,
        isTrue,
      );
    },
  );

  test(
    'A lost route cancels pending acceleration, not a healthy LAN client',
    () async {
      final fixture = await _Fixture.start();
      final original = await fixture.container.read(_provider.future);
      fixture.signal(true);
      await _delay(50);
      fixture.signal(false);
      await _delay(500);
      expect(fixture.probes, 0);
      expect(fixture.gateway.sockets, hasLength(1));
      expect(fixture.container.read(_provider).requireValue, same(original));
    },
  );

  test(
    'Background route changes are ignored until the foreground probe',
    () async {
      final fixture = await _Fixture.start();
      final original = await fixture.container.read(_provider.future);
      fixture.signal(true);
      await _delay(50);
      fixture.lifecycle.setLifecycleState(AppLifecycleState.paused);
      fixture.signal(false);
      fixture.signal(true);
      await _delay(500);
      expect(fixture.probes, 0);
      fixture.lifecycle.setLifecycleState(AppLifecycleState.resumed);
      await _until(() => fixture.probes == 1);
      await _delay(450);
      expect(fixture.probes, 1);
      expect(fixture.gateway.sockets, hasLength(1));
      expect(fixture.container.read(_provider).requireValue, same(original));
    },
  );

  test(
    'A route event during authentication joins the existing reconnect',
    () async {
      final fixture = await _Fixture.start(stallSecondHello: true);
      final original = await fixture.container.read(_provider.future);
      final reconnect = fixture.container
          .read(_provider.notifier)
          .reconnectNow();
      await fixture.secondHello.future.timeout(const Duration(seconds: 5));
      fixture.signal(true);
      await _delay(450);
      fixture.signal(true);
      await _delay(450);
      expect(fixture.gateway.sockets, hasLength(2));
      expect(fixture.probes, 0);
      fixture.releaseSecondHello.complete();
      await reconnect;
      final replacement = fixture.container.read(_provider).requireValue;
      await _until(() => fixture.probes == 1);
      await _delay(450);
      expect(fixture.probes, 1);
      expect(fixture.gateway.sockets, hasLength(2));
      expect(replacement, isNot(same(original)));
      expect(fixture.container.read(_provider).requireValue, same(replacement));
    },
  );

  test('A blocked configuration does not retry on a new route', () async {
    final fixture = await _Fixture.start(invalidToken: true);
    await expectLater(
      fixture.container.read(_provider.future),
      throwsA(isA<StateError>()),
    );
    // Repair storage without refreshing the controller; only explicit retry
    // should recover a blocked state, not an unrelated network notification.
    await fixture.repository.savePairedHost(fixture.host, 'valid-test-token');
    fixture.signal(true);
    await _delay(650);
    expect(fixture.gateway.sockets, isEmpty);
    expect(fixture.container.read(_provider).hasError, isTrue);
    await fixture.container.read(_provider.notifier).reconnectNow();
    expect(fixture.gateway.sockets, hasLength(1));
    expect(fixture.container.read(_provider).hasValue, isTrue);
  });
}

final class _Fixture {
  _Fixture(
    this.gateway,
    this.container,
    this.changes,
    this.lifecycle,
    this.repository,
    this.host,
    this._count,
    this.secondHello,
    this.releaseSecondHello,
  );

  final DirectRuntimeGateway gateway;
  final ProviderContainer container;
  final StreamController<NetworkPathChange?> changes;
  final ControlledAppLifecycle lifecycle;
  final MemoryHostRepository repository;
  final PairedHostProfile host;
  final int Function() _count;
  final Completer<void> secondHello;
  final Completer<void> releaseSecondHello;
  int get probes => _count();

  void signal(bool available) =>
      changes.add(NetworkPathChange(available: available));

  static Future<_Fixture> start({
    bool ignoreFirstProbes = false,
    bool stallSecondHello = false,
    bool invalidToken = false,
  }) async {
    var probes = 0;
    final secondHello = Completer<void>();
    final releaseSecondHello = Completer<void>();
    final gateway = await DirectRuntimeGateway.start(
      response: (request, number) async {
        if (request['type'] == 'mobile.hello' &&
            number == 2 &&
            stallSecondHello) {
          if (!secondHello.isCompleted) secondHello.complete();
          await releaseSecondHello.future;
        }
        if (request['type'] == 'mobile.status.get') {
          probes++;
          if (number == 1 && ignoreFirstProbes) return null;
        }
        return <String, Object?>{};
      },
    );
    addTearDown(gateway.dispose);
    final changes = StreamController<NetworkPathChange?>.broadcast();
    addTearDown(changes.close);
    final lifecycle = ControlledAppLifecycle(AppLifecycleState.resumed);
    final repository = MemoryHostRepository();
    final host = PairedHostProfile(
      id: _host,
      displayName: 'Network Path Host',
      endpoint: gateway.endpoint,
      runtimeId: _host,
      deviceId: 'network-path-device',
      pairedAt: DateTime.now().toUtc(),
    );
    await repository.savePairedHost(host, invalidToken ? '' : 'test-token');
    final container = ProviderContainer(
      overrides: [
        hostRepositoryProvider.overrideWithValue(repository),
        cloudAccountRepositoryProvider.overrideWithValue(
          MemoryCloudAccountRepository(),
        ),
        appLifecycleControllerProvider.overrideWith(() => lifecycle),
        hostConnectionControllerProvider(_host).overrideWith(
          () => HostConnectionController(
            timing: const HostConnectionTiming(
              probeInterval: Duration(hours: 1),
            ),
          ),
        ),
        networkPathChangesProvider.overrideWith((ref) => changes.stream),
      ],
    );
    addTearDown(container.dispose);
    final listener = container.listen(_provider, (_, _) {});
    addTearDown(listener.close);
    addTearDown(() {
      if (!releaseSecondHello.isCompleted) releaseSecondHello.complete();
    });
    await _until(() => changes.hasListener);
    return _Fixture(
      gateway,
      container,
      changes,
      lifecycle,
      repository,
      host,
      () => probes,
      secondHello,
      releaseSecondHello,
    );
  }
}

Future<void> _delay(int ms) => Future<void>.delayed(Duration(milliseconds: ms));

Future<void> _until(bool Function() condition) async {
  final deadline = DateTime.now().add(const Duration(seconds: 10));
  while (!condition()) {
    if (DateTime.now().isAfter(deadline)) {
      throw TimeoutException('Condition was not reached.');
    }
    await _delay(10);
  }
}
