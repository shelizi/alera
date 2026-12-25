import 'package:alera/src/features/configuration_sync/application/configuration_sync_controller.dart';
import 'package:alera/src/features/settings/application/settings_providers.dart';
import 'package:alera/src/features/settings/application/settings_repository.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

class _Host implements RuntimeHostClient, RuntimeHostCapabilityClient {
  _Host(this.status, {this.supported = true});

  final Map<String, Object?> status;
  final bool supported;
  final calls = <String>[];
  final payloads = <Map<String, Object?>>[];

  @override
  Stream<RuntimeHostEvent> get runtimeEvents => const Stream.empty();

  @override
  Future<bool> supportsRuntimeCapability(String capability) async =>
      capability == 'configurationSyncV1' && supported;

  @override
  Future<Object?> runtimeRequest(
    String type, [
    Map<String, Object?> payload = const <String, Object?>{},
    Duration? timeout,
  ]) async {
    calls.add(type);
    payloads.add(payload);
    return switch (type) {
      'account.status' => status,
      'configuration.cloud.head' => <String, Object?>{'head': null},
      _ => throw StateError('Unexpected request: $type'),
    };
  }
}

class _Settings implements SettingsRepository {
  @override
  Future<AleraSettings> load() async => AleraSettings.defaults;

  @override
  Future<void> save(AleraSettings settings) async {}
}

const _bound = <String, Object?>{
  'privateCloudEnabled': true,
  'canEnable': true,
  'selfHostedCloudConfigured': true,
  'selfHostedAccountBound': true,
  'activeOrigin': 'https://alera.example',
  'account': {'accountId': 'private'},
};

ProviderContainer _container(_Host host) {
  final container = ProviderContainer(
    overrides: [
      runtimeHostClientProvider.overrideWithValue(host),
      runtimeHostCapabilityClientProvider.overrideWithValue(host),
      settingsRepositoryProvider.overrideWithValue(_Settings()),
    ],
  );
  addTearDown(container.dispose);
  container.listen(configurationSyncServiceProvider, (_, _) {});
  return container;
}

void main() {
  test(
    'unsupported Host fails before reading account or contacting Cloud',
    () async {
      final host = _Host({}, supported: false);
      final container = _container(host);
      await expectLater(
        container.read(configurationSyncServiceProvider.future),
        throwsA(isA<StateError>()),
      );
      expect(host.calls, isEmpty);
    },
  );

  for (final status in <Map<String, Object?>>[
    {
      'account': {'accountId': 'old'},
    },
    {..._bound, 'privateCloudEnabled': false},
    {..._bound, 'canEnable': false},
    {..._bound, 'selfHostedCloudConfigured': false},
    {..._bound, 'selfHostedAccountBound': false},
    {..._bound, 'activeOrigin': null},
    {..._bound, 'account': <String, Object?>{}},
  ]) {
    test('rejects incomplete private Cloud policy: $status', () async {
      final host = _Host(status);
      final container = _container(host);
      await expectLater(
        container.read(configurationSyncServiceProvider.future),
        throwsA(isA<StateError>()),
      );
      expect(host.calls, ['account.status']);
    });
  }

  test(
    'bound private account may request configuration using its account ID',
    () async {
      final host = _Host(_bound);
      final container = _container(host);
      final service = await container.read(
        configurationSyncServiceProvider.future,
      );
      expect(await service.cloud.head(), isNull);
      expect(host.calls, ['account.status', 'configuration.cloud.head']);
      expect(host.payloads.last, {
        'accountId': 'private',
        'expectedOrigin': 'https://alera.example',
      });
    },
  );
}
