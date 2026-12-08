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
import 'package:alera_mobile/src/features/terminal/application/terminal_session_controller.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/controlled_app_lifecycle.dart';
import 'support/memory_cloud_account_repository.dart';
import 'support/memory_host_repository.dart';
import 'support/relay_runtime_gateway.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test(
    'Cloud retry deadline survives resume, path events and manual retries',
    () async {
      final gateway = await RelayRuntimeGateway.start();
      addTearDown(gateway.dispose);
      final port = await _unusedPort();
      final hosts = MemoryHostRepository();
      await hosts.savePairedHost(
        PairedHostProfile(
          id: 'runtime-1',
          displayName: 'Alera Host',
          endpoint: 'ws://127.0.0.1:$port',
          runtimeId: 'runtime-1',
          deviceId: 'device-1',
          pairedAt: DateTime.now().toUtc(),
        ),
        'test-token',
      );
      final lifecycle = ControlledAppLifecycle(AppLifecycleState.resumed);
      final changes = StreamController<NetworkPathChange?>.broadcast();
      addTearDown(changes.close);
      final relay = RelayCloudFixture(
        gateway,
        grantFailure: (attempt) => attempt == 1
            ? const AleraCloudException(
                'busy',
                statusCode: 429,
                retryAfter: Duration(seconds: 8),
              )
            : null,
      );
      final container = ProviderContainer(
        overrides: [
          hostRepositoryProvider.overrideWithValue(hosts),
          cloudAccountRepositoryProvider.overrideWithValue(
            MemoryCloudAccountRepository([
              CloudAccountSession(
                account: const CloudAccountProfile(
                  id: 'account-1',
                  email: 'test@example.com',
                ),
                accessToken: 'test-access',
                refreshToken: 'test-refresh',
                accessTokenExpiresAt: DateTime.now().toUtc().add(
                  const Duration(hours: 1),
                ),
              ),
            ]),
          ),
          cloudRelayIdentityRepositoryProvider.overrideWithValue(relay),
          aleraRelayCloudApiProvider.overrideWithValue(relay),
          appLifecycleControllerProvider.overrideWith(() => lifecycle),
          networkPathChangesProvider.overrideWith((ref) => changes.stream),
        ],
      );
      addTearDown(container.dispose);
      final provider = hostConnectionControllerProvider('runtime-1');
      final listener = container.listen(provider, (_, _) {});
      addTearDown(listener.close);
      final terminal = terminalSessionControllerProvider('runtime-1', 'tab-1');
      final terminalListener = container.listen(terminal, (_, _) {});
      addTearDown(terminalListener.close);
      final terminalFailure = expectLater(
        container.read(terminal.future),
        throwsA(isA<AleraCloudException>()),
      );
      await expectLater(
        container.read(provider.future),
        throwsA(isA<AleraCloudException>()),
      );
      expect(relay.grantCalls, 1);
      final elapsed = Stopwatch()..start();
      await terminalFailure;
      await container.read(terminal.notifier).reconnect();
      expect(relay.grantCalls, 1);
      terminalListener.close();
      final controller = container.read(provider.notifier);
      lifecycle.setLifecycleState(AppLifecycleState.paused);
      changes.add(const NetworkPathChange(available: false));
      lifecycle.setLifecycleState(AppLifecycleState.resumed);
      changes.add(const NetworkPathChange(available: true));
      await Future.wait(List.generate(8, (_) => controller.reconnectNow()));
      await expectLater(
        controller.requireUsableClient(),
        throwsA(isA<AleraCloudException>()),
      );
      await Future<void>.delayed(const Duration(milliseconds: 900));
      expect(relay.grantCalls, 1);
      expect(gateway.sockets, isEmpty);

      await _until(() {
        final state = container.read(provider);
        return !state.isLoading && !state.hasError && state.hasValue;
      });
      expect(
        elapsed.elapsed,
        greaterThanOrEqualTo(const Duration(milliseconds: 7000)),
      );
      expect(relay.grantCalls, 2);
      expect(gateway.sockets, hasLength(1));
      expect(gateway.hellos, hasLength(1));
      expect(container.read(provider).requireValue.transport, 'relay');
    },
  );
}

Future<int> _unusedPort() async {
  final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
  final port = server.port;
  await server.close(force: true);
  return port;
}

Future<void> _until(bool Function() condition) async {
  final deadline = DateTime.now().add(const Duration(seconds: 12));
  while (!condition()) {
    if (DateTime.now().isAfter(deadline)) {
      throw TimeoutException('Condition was not reached.');
    }
    await Future<void>.delayed(const Duration(milliseconds: 10));
  }
}
