import 'dart:async';

import 'package:alera_mobile/src/app/lifecycle/app_lifecycle_controller.dart';
import 'package:alera_mobile/src/features/accounts/application/cloud_account_providers.dart';
import 'package:alera_mobile/src/features/hosts/application/host_providers.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_health.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:logging/logging.dart';

import 'support/controlled_app_lifecycle.dart';
import 'support/direct_runtime_gateway.dart';
import 'support/memory_cloud_account_repository.dart';
import 'support/memory_host_repository.dart';

const _interval = Duration(milliseconds: 100);
const _host = 'heartbeat-host';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('A silent open socket is detected and replaced', () async {
    var ignored = 0;
    final gateway = await DirectRuntimeGateway.start(
      response: (request, number) {
        if (request['type'] == 'mobile.status.get' && number == 1) {
          ignored++;
          return null;
        }
        return <String, Object?>{};
      },
    );
    final container = await _container(gateway);
    final provider = hostConnectionControllerProvider(_host);
    final original = await container.read(provider.future);
    await _until(() => ignored == 1);
    expect(gateway.sockets, hasLength(1));
    expect(original.isConnectionUsable, isTrue);
    await _until(() {
      final state = container.read(provider);
      return !state.isLoading &&
          state.hasValue &&
          !identical(state.requireValue, original);
    });
    expect(ignored, 2);
    expect(gateway.sockets, hasLength(2));
    expect(original.isConnectionUsable, isFalse);
    expect(container.read(provider).requireValue.isConnectionUsable, isTrue);
    final health = hostConnectionHealthControllerProvider(_host);
    await _until(() => container.read(health).diagnostics.recovered == 1);
    final metrics = container.read(health).diagnostics;
    expect(metrics.outages, 1);
    expect(metrics.recoveryAttempts, 1);
    expect(metrics.recoverySuccessPercent, 100);
    expect(metrics.lastRecovery, isNotNull);
  });

  test('A late confirmation keeps the socket', () async {
    var probes = 0;
    final gateway = await DirectRuntimeGateway.start(
      response: (request, _) async {
        if (request['type'] != 'mobile.status.get') return <String, Object?>{};
        probes++;
        if (probes == 1) return null;
        // Longer than the first check waits, shorter than the second.
        if (probes == 2) await Future<void>.delayed(const Duration(seconds: 6));
        return <String, Object?>{};
      },
    );
    final container = await _container(
      gateway,
      confirmationTimeout: const Duration(seconds: 12),
    );
    final provider = hostConnectionControllerProvider(_host);
    final original = await container.read(provider.future);
    await _until(() => probes >= 3, within: const Duration(seconds: 20));
    expect(gateway.sockets, hasLength(1));
    expect(container.read(provider).requireValue, same(original));
    expect(original.isConnectionUsable, isTrue);
  });

  test('A missed reply is logged without address or identity', () async {
    final lines = <String>[];
    final records = Logger.root.onRecord.listen(
      (record) => lines.add(record.message),
    );
    addTearDown(records.cancel);
    var probes = 0;
    final gateway = await DirectRuntimeGateway.start(
      response: (request, _) {
        if (request['type'] != 'mobile.status.get') return <String, Object?>{};
        return ++probes == 1 ? null : <String, Object?>{};
      },
    );
    final container = await _container(gateway);
    await container.read(hostConnectionControllerProvider(_host).future);
    await _until(() => probes >= 2);
    expect(
      lines.singleWhere((line) => line.startsWith('heartbeat unanswered')),
      'heartbeat unanswered: attempt=1 waited=4s received=false '
      'transport=direct repeats=0',
    );
  });

  test('A single missed reply is confirmed on the existing socket', () async {
    var probes = 0;
    final gateway = await DirectRuntimeGateway.start(
      response: (request, _) {
        if (request['type'] == 'mobile.status.get' && ++probes == 1) {
          return null;
        }
        return <String, Object?>{};
      },
    );
    final container = await _container(gateway);
    final provider = hostConnectionControllerProvider(_host);
    final original = await container.read(provider.future);
    await _until(() => probes >= 2);
    await Future<void>.delayed(const Duration(milliseconds: 250));
    expect(gateway.sockets, hasLength(1));
    expect(container.read(provider).requireValue, same(original));
    expect(original.isConnectionUsable, isTrue);
  });

  test('Healthy foreground probes do not replace the client', () async {
    var probes = 0;
    final gateway = await DirectRuntimeGateway.start(
      response: (request, _) {
        if (request['type'] == 'mobile.status.get') probes++;
        return <String, Object?>{};
      },
    );
    final container = await _container(gateway);
    final provider = hostConnectionControllerProvider(_host);
    final original = await container.read(provider.future);
    await _until(() => probes >= 2);
    expect(gateway.sockets, hasLength(1));
    expect(container.read(provider).requireValue, same(original));
    expect(original.isConnectionUsable, isTrue);
    final health = hostConnectionHealthControllerProvider(_host);
    await _until(() => container.read(health).diagnostics.lastProbeRtt != null);
    expect(container.read(health).diagnostics.outages, 0);
  });

  test('Background cancels heartbeat and resume probes immediately', () async {
    var probes = 0;
    final gateway = await DirectRuntimeGateway.start(
      response: (request, _) {
        if (request['type'] == 'mobile.status.get') probes++;
        return <String, Object?>{};
      },
    );
    final lifecycle = ControlledAppLifecycle(AppLifecycleState.resumed);
    final container = await _container(gateway, lifecycle: lifecycle);
    final provider = hostConnectionControllerProvider(_host);
    final original = await container.read(provider.future);
    await _until(() => probes >= 1);
    lifecycle.setLifecycleState(AppLifecycleState.paused);
    final pausedCount = probes;
    await Future<void>.delayed(const Duration(milliseconds: 350));
    expect(probes, pausedCount);
    lifecycle.setLifecycleState(AppLifecycleState.resumed);
    await _until(() => probes > pausedCount);
    expect(container.read(provider).requireValue, same(original));
    expect(gateway.sockets, hasLength(1));
  });

  test('Manual reconnect retires an in-flight heartbeat', () async {
    final pending = Completer<void>();
    final gateway = await DirectRuntimeGateway.start(
      response: (request, number) {
        if (request['type'] == 'mobile.status.get' && number == 1) {
          if (!pending.isCompleted) pending.complete();
          return null;
        }
        return <String, Object?>{};
      },
    );
    final container = await _container(gateway);
    final provider = hostConnectionControllerProvider(_host);
    final original = await container.read(provider.future);
    await pending.future.timeout(const Duration(seconds: 5));
    await container.read(provider.notifier).reconnectNow();
    final replacement = container.read(provider).requireValue;
    expect(replacement, isNot(same(original)));
    await Future<void>.delayed(const Duration(milliseconds: 350));
    expect(gateway.sockets, hasLength(2));
    expect(container.read(provider).requireValue, same(replacement));
    expect(replacement.isConnectionUsable, isTrue);
    final metrics = container
        .read(hostConnectionHealthControllerProvider(_host))
        .diagnostics;
    expect(metrics.outages, 0);
    expect(metrics.recoveryAttempts, 0);
  });
}

Future<ProviderContainer> _container(
  DirectRuntimeGateway gateway, {
  ControlledAppLifecycle? lifecycle,
  Duration confirmationTimeout = const Duration(seconds: 4),
}) async {
  addTearDown(gateway.dispose);
  final repository = MemoryHostRepository();
  await repository.savePairedHost(
    PairedHostProfile(
      id: _host,
      displayName: 'Heartbeat Host',
      endpoint: gateway.endpoint,
      runtimeId: _host,
      deviceId: 'heartbeat-device',
      pairedAt: DateTime.now().toUtc(),
    ),
    'test-token',
  );
  final container = ProviderContainer(
    overrides: [
      hostRepositoryProvider.overrideWithValue(repository),
      cloudAccountRepositoryProvider.overrideWithValue(
        MemoryCloudAccountRepository(),
      ),
      appLifecycleControllerProvider.overrideWith(
        () => lifecycle ?? ControlledAppLifecycle(AppLifecycleState.resumed),
      ),
      hostConnectionControllerProvider(_host).overrideWith(
        () => HostConnectionController(
          timing: HostConnectionTiming(
            probeInterval: _interval,
            confirmationTimeout: confirmationTimeout,
          ),
        ),
      ),
    ],
  );
  addTearDown(container.dispose);
  final listener = container.listen(
    hostConnectionControllerProvider(_host),
    (_, _) {},
  );
  addTearDown(listener.close);
  return container;
}

Future<void> _until(
  bool Function() condition, {
  Duration within = const Duration(seconds: 10),
}) async {
  final deadline = DateTime.now().add(within);
  while (!condition()) {
    if (DateTime.now().isAfter(deadline)) {
      throw TimeoutException('Condition was not reached.');
    }
    await Future<void>.delayed(const Duration(milliseconds: 10));
  }
}
