import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/app/navigation/last_opened_location.dart';
import 'package:alera_mobile/src/app/navigation/last_opened_location_coordinator.dart';
import 'package:alera_mobile/src/app/navigation/last_opened_location_store.dart';
import 'package:alera_mobile/src/features/accounts/application/cloud_account_providers.dart';
import 'package:alera_mobile/src/features/accounts/infra/alera_cloud_api.dart';
import 'package:alera_mobile/src/features/hosts/application/host_providers.dart';
import 'package:alera_mobile/src/features/hosts/application/paired_hosts_controller.dart';
import 'package:alera_mobile/src/features/hosts/application/revoked_host_cleanup.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/management_agent/application/mobile_management_memories.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_health.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_retry_policy.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_revocation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/memory_cloud_account_repository.dart';
import 'support/memory_host_repository.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('only an answer that names the device as revoked counts', () {
    for (final error in <Object>[
      StateError(hostRevokedMessage),
      const AleraCloudException('gone', code: 'mobile_device_revoked'),
    ]) {
      expect(isDeviceRevocation(error), isTrue, reason: '$error');
      expect(hostFailureCause(error), 'device_revoked');
      expect(hostRetryDelay(0, error, immediate: true), revokedRetryDelay);
    }
    for (final error in <Object>[
      TimeoutException('slow'),
      const SocketException('no route'),
      StateError('mobile device is not paired'),
      StateError('mobile device token is invalid'),
      const AleraCloudException('down', statusCode: 503),
      const AleraCloudException('off', statusCode: 403, code: 'relay_disabled'),
      const AleraCloudException(
        'signed out',
        statusCode: 401,
        code: 'session_revoked',
      ),
    ]) {
      expect(isDeviceRevocation(error), isFalse, reason: '$error');
    }
  });

  test('only the screens of the revoked Host are closed', () async {
    for (final (open, closes) in [('a', true), ('b', false), (null, false)]) {
      final done = <String>[];
      await RevokedHostCleanup(
        openHostId: () => open,
        returnToHostList: () => done.add('list'),
        forgetChats: (id) => done.add('chats $id'),
        forgetCaches: (id) => done.add('caches $id'),
        forgetLocation: (id) async => done.add('location $id'),
      ).run('a');
      expect(done, [if (closes) 'list', 'chats a', 'caches a', 'location a']);
    }
    final done = <String>[];
    await RevokedHostCleanup(
      openHostId: () => 'a',
      returnToHostList: () => done.add('list'),
      forgetChats: (id) => done.add('chats $id'),
      forgetCaches: (id) => done.add('caches $id'),
      forgetLocation: (id) async => done.add('location $id'),
    ).run('a', keepUnsent: true);
    expect(done, ['list', 'caches a', 'location a']);
  });

  test(
    'a revoked phone forgets the Host and returns once paired again',
    () async {
      final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      final sockets = <WebSocket>[];
      addTearDown(() async {
        for (final socket in sockets) {
          await socket.close();
        }
        await server.close(force: true);
      });
      var greetings = 0;
      final subscription = server.listen((request) async {
        final socket = await WebSocketTransformer.upgrade(request);
        sockets.add(socket);
        socket.listen((raw) {
          if (socket.readyState != WebSocket.open) return;
          final message = jsonDecode(raw as String) as Map<String, Object?>;
          var revoked = false;
          if (message['type'] == 'mobile.hello') {
            greetings++;
            final payload = message['payload']! as Map<String, Object?>;
            revoked = payload['deviceToken'] != 'token-2';
          }
          socket.add(
            jsonEncode({
              'id': message['id'],
              'ok': !revoked,
              if (revoked) 'error': hostRevokedMessage,
              'payload': <String, Object?>{},
            }),
          );
        });
      });
      addTearDown(subscription.cancel);

      PairedHostProfile profile(DateTime pairedAt) => PairedHostProfile(
        id: 'runtime-1',
        displayName: 'Alera Host',
        endpoint: 'ws://${server.address.address}:${server.port}',
        runtimeId: 'runtime-1',
        deviceId: 'device-1',
        pairedAt: pairedAt,
      );
      final repository = MemoryHostRepository();
      await repository.savePairedHost(profile(DateTime.utc(2027)), 'token-1');
      final memories = MobileManagementMemories();
      final before = memories.of('runtime-1', 'pairing').agent
        ..roomDraft = 'unsent';
      final container = ProviderContainer(
        overrides: [
          hostRepositoryProvider.overrideWithValue(repository),
          cloudAccountRepositoryProvider.overrideWithValue(
            MemoryCloudAccountRepository(),
          ),
          mobileManagementMemoriesProvider.overrideWithValue(memories),
          lastOpenedLocationStoreProvider.overrideWithValue(_NoLocation()),
        ],
      );
      addTearDown(container.dispose);
      final provider = hostConnectionControllerProvider('runtime-1');
      final connection = container.listen(provider, (_, _) {});
      addTearDown(connection.close);

      await expectLater(
        container.read(provider.future),
        throwsA(isA<StateError>()),
      );
      await pumpEventQueue();
      expect(before.roomDraft, isEmpty);
      final health = container.read(
        hostConnectionHealthControllerProvider('runtime-1'),
      );
      expect(health.error, 'device_revoked');
      expect(
        health.nextRetryAt!.difference(DateTime.now().toUtc()),
        greaterThan(const Duration(minutes: 4)),
      );
      expect(greetings, 1);

      await repository.savePairedHost(
        profile(DateTime.utc(2027, 1, 2)),
        'token-2',
      );
      container.invalidate(pairedHostsControllerProvider);
      final deadline = DateTime.now().add(const Duration(seconds: 5));
      while (!container.read(provider).hasValue ||
          container.read(provider).hasError) {
        expect(DateTime.now().isBefore(deadline), isTrue);
        await Future<void>.delayed(const Duration(milliseconds: 20));
      }
      expect(greetings, 2);
    },
  );
}

class _NoLocation implements LastOpenedLocationStore {
  @override
  Future<LastOpenedLocation?> load() async => null;

  @override
  Future<void> save(LastOpenedLocation location) async {}

  @override
  Future<void> clear() async {}
}
