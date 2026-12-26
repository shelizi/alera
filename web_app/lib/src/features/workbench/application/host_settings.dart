import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'host_settings.g.dart';

/// Settings of the Host that make sense from afar. Null with a Host that does
/// not share them.
@Riverpod(retry: neverRetry)
class HostSettings extends _$HostSettings {
  @override
  Future<PortableHostSettings?> build(String runtimeId) async {
    final client = await ref.watch(hostConnectionProvider(runtimeId).future);
    return client.supportsPortableSettings
        ? await client.loadPortableSettings()
        : null;
  }

  Future<void> change(Map<String, Object?> patch) async {
    final client = await ref.read(hostConnectionProvider(runtimeId).future);
    try {
      final saved = await client.updatePortableSettings(patch);
      if (ref.mounted) state = AsyncData(saved);
    } on Object {
      // Another app may have changed them since they were read.
      if (ref.mounted) ref.invalidateSelf();
      rethrow;
    }
  }
}

/// What is left of the plans of the Agents. Null with a Host that cannot tell.
@Riverpod(retry: neverRetry)
class AgentQuotas extends _$AgentQuotas {
  bool _force = false;

  @override
  Future<QuotaSnapshotState?> build(String runtimeId) async {
    final force = _force;
    _force = false;
    final client = await ref.watch(hostConnectionProvider(runtimeId).future);
    return client.supportsAgentQuotas
        ? await client.fetchAgentQuotas(forceRefresh: force)
        : null;
  }

  /// Asks the providers again instead of returning what the Host remembers.
  void refresh() {
    _force = true;
    ref.invalidateSelf();
  }
}
