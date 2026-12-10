import 'dart:io';

import 'package:alera_configuration/alera_configuration.dart';
import 'package:alera/src/features/settings/application/settings_providers.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:logging/logging.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';
part 'configuration_sync_controller.g.dart';

@riverpod
Future<ConfigurationSyncService> configurationSyncService(Ref ref) async {
  final client = ref.watch(runtimeHostClientProvider);
  final capabilities = ref.watch(runtimeHostCapabilityClientProvider);
  if (!await capabilities.supportsRuntimeCapability('configurationSyncV1')) {
    throw StateError('Update the runtime to synchronize configuration.');
  }
  final status = jsonMap(await client.runtimeRequest('account.status'));
  if (status['privateCloudEnabled'] != true || status['canEnable'] != true) {
    throw StateError(
      'Enable your private server in Settings > Alera Account before synchronizing preferences.',
    );
  }
  if (status['selfHostedCloudConfigured'] != true ||
      status['selfHostedAccountBound'] != true) {
    throw StateError(
      'Sign in to the configured private server before synchronizing preferences.',
    );
  }
  await ref.watch(settingsRepositoryProvider).load();
  final accountId = jsonMap(status['account'])['accountId'] as String?;
  final origin = status['activeOrigin'] as String?;
  if (origin == null) throw StateError('Private server is unavailable.');
  if (accountId == null) {
    throw StateError('Sign in from Settings > Alera Account first.');
  }
  return ConfigurationSyncService(
    preferencesOnly: true,
    privateOrigin: origin,
    retain: () => ref.keepAlive().close,
    cloud: RpcConfigurationCloud(
      (action, payload) =>
          client.runtimeRequest('configuration.cloud.$action', {
            'accountId': accountId,
            'expectedOrigin': origin,
            if (action == 'publish') 'operation': payload else ...payload,
          }),
    ),
    target: RuntimeConfigurationTarget(
      accountId: accountId,
      label: Platform.localHostname,
      request: (action, payload) => client.runtimeRequest(action, payload),
    ),
  );
}

@riverpod
class ConfigurationSyncController extends _$ConfigurationSyncController {
  @override
  Future<ConfigurationScreenState> build(
    ConfigurationSyncService service,
  ) async => ConfigurationScreenState(review: await service.review());

  Future<void> refresh({int? revision}) => _run(
    () async => state.requireValue.copyWith(
      review: await service.review(historicalRevision: revision),
    ),
  );
  Future<void> loadHistory() => _run(
    () async =>
        state.requireValue.copyWith(history: await service.cloud.history()),
  );
  void choose(ConfigurationDifference difference, ConfigurationChoice choice) {
    difference.choice = choice;
    difference.customResult = null;
    state = AsyncData(state.requireValue.copyWith());
  }

  void rename(ConfigurationDifference difference, String name) {
    difference.rename(name);
    state = AsyncData(state.requireValue.copyWith());
  }

  void chooseAll(ConfigurationChoice choice) {
    state.requireValue.review!.merge.chooseAll(choice);
    state = AsyncData(state.requireValue.copyWith());
  }

  Future<void> apply({required bool upload}) => _run(() async {
    await service.apply(state.requireValue.review!, upload: upload);
    return ConfigurationScreenState(review: await service.review());
  });
  Future<void> retry() => _run(() async {
    await service.retryPending();
    return ConfigurationScreenState(review: await service.review());
  });
  Future<void> _run(
    Future<ConfigurationScreenState> Function() operation,
  ) async {
    if (state.requireValue.busy) return;
    final keepAlive = ref.keepAlive();
    final releaseService = service.retain?.call();
    state = AsyncData(state.requireValue.copyWith(busy: true));
    try {
      final next = await operation();
      if (ref.mounted) state = AsyncData(next);
    } catch (error, stack) {
      Logger('ConfigurationSync')
          .warning('Configuration operation failed', error, stack);
      if (!ref.mounted) return;
      var previous = state.requireValue;
      try {
        final review = previous.review;
        if (review != null) {
          previous = previous.copyWith(
            review: await service.recoverReview(review),
          );
        }
      } catch (_) {
        /* Keep the original failure when the target disconnected. */
      }
      if (ref.mounted) {
        state = AsyncData(previous.copyWith(error: error.toString()));
      }
    } finally {
      releaseService?.call();
      keepAlive.close();
    }
  }
}
