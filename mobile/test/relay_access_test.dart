import 'dart:async';

import 'package:alera_mobile/src/app/navigation/last_opened_location.dart';
import 'package:alera_mobile/src/app/navigation/last_opened_location_coordinator.dart';
import 'package:alera_mobile/src/app/navigation/last_opened_location_store.dart';
import 'package:alera_mobile/src/features/accounts/application/cloud_account_providers.dart';
import 'package:alera_mobile/src/features/accounts/domain/cloud_account_session.dart';
import 'package:alera_mobile/src/features/accounts/infra/alera_cloud_api.dart';
import 'package:alera_mobile/src/features/hosts/application/host_providers.dart';
import 'package:alera_mobile/src/features/hosts/application/paired_hosts_controller.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/management_agent/application/mobile_management_memories.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_health.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_retry_policy.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_revocation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/direct_runtime_gateway.dart';
import 'support/memory_cloud_account_repository.dart';
import 'support/memory_host_repository.dart';
import 'support/relay_runtime_gateway.dart';
import 'support/unused_port.dart';

const _host = 'runtime-1';
final _provider = hostConnectionControllerProvider(_host);

const _notApproved = AleraCloudException(
  'not approved',
  statusCode: 403,
  code: 'relay_disabled',
);
const _expired = AleraCloudException('expired', statusCode: 401);
const _unavailable = AleraCloudException(
  'unavailable',
  statusCode: 404,
  code: 'runtime_unavailable',
);

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('only discovery says that the phone itself is refused', () async {
    for (final error in [_notApproved, _unavailable]) {
      expect(
        await isPhoneRefusedByRelay(error, () async => throw _notApproved),
        isTrue,
      );
      // The computer's side: this phone can still discover Hosts.
      expect(await isPhoneRefusedByRelay(error, () async {}), isFalse);
      expect(
        await isPhoneRefusedByRelay(
          error,
          () async => throw const AleraCloudException('down', statusCode: 503),
        ),
        isFalse,
      );
    }
    expect(
      await isPhoneRefusedByRelay(
        const AleraCloudException('down', statusCode: 503),
        () async => fail('not a refusal'),
      ),
      isFalse,
    );
    final denied = RelayAccessDenied(pairedDirectly: false);
    expect(hostFailureCause(denied), 'relay_not_approved');
    expect(
      hostRetryDelay(20, denied),
      lessThanOrEqualTo(const Duration(minutes: 1)),
    );
  });

  test('only a refused refresh asks to sign in again', () async {
    const expired = AleraCloudException('expired', statusCode: 401);
    expect(await isSignInRefused(expired, () async => throw expired), isTrue);
    expect(await isSignInRefused(expired, () async {}), isFalse);
    for (final failure in <Object>[
      TimeoutException('slow'),
      const AleraCloudException('down', statusCode: 503),
    ]) {
      expect(
        await isSignInRefused(expired, () async => throw failure),
        isFalse,
      );
    }
    expect(
      await isSignInRefused(_unavailable, () async => fail('not a 401')),
      isFalse,
    );
    expect(hostFailureCause(AccountSignInRequired()), 'sign_in_required');
  });

  test('a removed phone keeps unsent text until it signs in again', () async {
    final fixture = await _Fixture.start(pairedDirectly: false);
    fixture.refreshRefused = true;
    await fixture.loseRelay(phoneRefused: false, failure: _expired);
    await _until(() => fixture.error == 'sign_in_required');
    await pumpEventQueue();
    expect(fixture.draft, 'unsent');

    fixture.refreshRefused = false;
    fixture.refusal = null;
    await fixture.container.read(_provider.notifier).reconnectNow();
    await _until(() => fixture.connectedBy == 'relay');
    expect(fixture.draft, 'unsent');
  });

  test('a token that can still be refreshed changes nothing', () async {
    final fixture = await _Fixture.start(pairedDirectly: false);
    await fixture.loseRelay(phoneRefused: false, failure: _expired);
    await _until(() => fixture.relay.grantCalls > 2);
    await pumpEventQueue();
    expect(fixture.error, isNot('sign_in_required'));
  });

  test('a relay-only Host is cleared and returns once approved', () async {
    final fixture = await _Fixture.start(pairedDirectly: false);
    await fixture.loseRelay(phoneRefused: true);
    await _until(() => fixture.error == 'relay_not_approved');
    await _until(() => fixture.draft.isEmpty);

    fixture.refusal = null;
    fixture.phoneRefused = false;
    await fixture.container.read(_provider.notifier).reconnectNow();
    await _until(() => fixture.connectedBy == 'relay');
  });

  test('a direct pairing keeps unsent text and is still used', () async {
    final fixture = await _Fixture.start(pairedDirectly: true);
    await fixture.loseRelay(phoneRefused: true);
    await _until(() => fixture.error == 'relay_not_approved');
    await pumpEventQueue();
    expect(fixture.draft, 'unsent');

    final direct = await DirectRuntimeGateway.start(
      port: fixture.directPort,
      response: (_, _) => {},
    );
    addTearDown(direct.dispose);
    await fixture.container.read(_provider.notifier).reconnectNow();
    await _until(() => fixture.connectedBy == 'direct');
    expect(fixture.draft, 'unsent');
  });

  test('a computer that left the relay clears nothing', () async {
    final fixture = await _Fixture.start(pairedDirectly: false);
    await fixture.loseRelay(phoneRefused: false);
    await _until(() => fixture.relay.grantCalls > 1);
    await pumpEventQueue();
    expect(fixture.error, isNot('relay_not_approved'));
    expect(fixture.draft, 'unsent');
  });
}

final class _Fixture {
  late final ProviderContainer container;
  late final RelayRuntimeGateway gateway;
  late final RelayCloudFixture relay;
  late final int directPort;
  final memories = MobileManagementMemories();
  Object? refusal;
  bool phoneRefused = false;
  bool refreshRefused = false;

  String get draft => memories.of(_host, 'pairing').agent.roomDraft;

  String? get error =>
      container.read(hostConnectionHealthControllerProvider(_host)).error;

  String? get connectedBy {
    final state = container.read(_provider);
    final client = state.asData?.value;
    return client != null && client.isConnectionUsable
        ? client.transport
        : null;
  }

  Future<void> loseRelay({
    required bool phoneRefused,
    AleraCloudException failure = _unavailable,
  }) async {
    memories.of(_host, 'pairing').agent.roomDraft = 'unsent';
    refusal = failure;
    this.phoneRefused = phoneRefused;
    await gateway.closeSocket(0);
  }

  static Future<_Fixture> start({required bool pairedDirectly}) async {
    final fixture = _Fixture();
    final gateway = await RelayRuntimeGateway.start();
    addTearDown(gateway.dispose);
    fixture.gateway = gateway;
    fixture.relay = RelayCloudFixture(
      gateway,
      grantFailure: (_) => fixture.refusal,
      discoveryFailure: () => fixture.phoneRefused ? _notApproved : null,
    );
    fixture.directPort = await unusedLoopbackPort();
    final repository = MemoryHostRepository();
    if (pairedDirectly) {
      await repository.savePairedHost(
        PairedHostProfile(
          id: _host,
          runtimeId: _host,
          displayName: 'Relay Host',
          endpoint: 'ws://127.0.0.1:${fixture.directPort}',
          deviceId: 'device-1',
          pairedAt: DateTime.now().toUtc(),
        ),
        'token',
      );
    }
    fixture.container = ProviderContainer(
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
        cloudRelayIdentityRepositoryProvider.overrideWithValue(fixture.relay),
        aleraRelayCloudApiProvider.overrideWithValue(fixture.relay),
        aleraCloudApiProvider.overrideWithValue(_Refresh(fixture)),
        mobileManagementMemoriesProvider.overrideWithValue(fixture.memories),
        lastOpenedLocationStoreProvider.overrideWithValue(_NoLocation()),
      ],
    );
    addTearDown(fixture.container.dispose);
    // The Host list watches it for as long as the app runs, and with it what
    // was last discovered.
    fixture.container.listen(availableHostsProvider, (_, _) {});
    final listener = fixture.container.listen(_provider, (_, _) {});
    addTearDown(listener.close);
    await fixture.container.read(_provider.future);
    return fixture;
  }
}

class _Refresh(final _Fixture fixture) extends Fake implements AleraCloudApi {
  @override
  Future<CloudAccountSession> refreshSession(
    CloudAccountSession session,
  ) async {
    if (fixture.refreshRefused) throw _expired;
    return session;
  }
}

class _NoLocation implements LastOpenedLocationStore {
  @override
  Future<LastOpenedLocation?> load() async => null;

  @override
  Future<void> save(LastOpenedLocation location) async {}

  @override
  Future<void> clear() async {}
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
