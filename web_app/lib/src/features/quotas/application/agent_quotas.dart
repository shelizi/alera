import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/quotas/domain/quota_reading.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'agent_quotas.g.dart';

/// What is left of the plans of the Agents, in the desktop's order. Null with
/// a Host that cannot tell.
@Riverpod(retry: neverRetry)
class AgentQuotas extends _$AgentQuotas {
  static const _refreshEvery = Duration(minutes: 5);

  bool _force = false;

  @override
  Future<List<QuotaSnapshot>?> build(String runtimeId) async {
    final force = _force;
    _force = false;
    final timer = Timer(_refreshEvery, ref.invalidateSelf);
    ref.onDispose(timer.cancel);
    final client = await ref.watch(hostConnectionProvider(runtimeId).future);
    final retried = client.events.listen((event) {
      if (event.name == 'agentQuotasChanged' &&
          event.payload['retried'] == true &&
          ref.mounted) {
        ref.invalidateSelf();
      }
    });
    ref.onDispose(retried.cancel);
    return client.supportsAgentQuotas
        ? sortedQuotaSnapshots(
            (await client.fetchAgentQuotas(forceRefresh: force)).snapshots,
          )
        : null;
  }

  /// Asks the providers again instead of returning what the Host remembers.
  void refresh() {
    _force = true;
    ref.invalidateSelf();
  }

  Future<MobileRuntimeClient> get _client =>
      ref.read(hostConnectionProvider(runtimeId).future);

  /// Asks only the provider of [snapshot], where the Host can.
  Future<void> refreshAccount(QuotaSnapshot snapshot) async {
    final client = await _client;
    if (!client.supportsAgentQuotaPartialRefresh) return refresh();
    final fresh = await client.fetchAgentQuotaAccount(
      provider: snapshot.provider,
      accountId: snapshot.accountId,
    );
    fresh.snapshots.forEach(_replace);
  }

  /// What the Host stored about the limit of [forecast].
  Future<QuotaHistory> history(
    QuotaSnapshot snapshot,
    QuotaForecast forecast,
  ) async => (await _client).fetchAgentQuotaHistory(
    provider: snapshot.provider,
    accountId: snapshot.accountId,
    periodLabel: forecast.periodLabel,
  );

  /// Spends one of the resets that Codex gives.
  Future<void> useCodexReset(String offerRevision) async {
    final result = await (await _client).consumeCodexResetCredit(offerRevision);
    _replace(result.snapshot);
    if (result.status == 'rejected') {
      throw StateError(result.reason ?? 'The reset was not used.');
    }
  }

  void _replace(QuotaSnapshot fresh) {
    final shown = ref.mounted ? state.value : null;
    if (shown == null) return;
    state = AsyncData([
      for (final snapshot in shown)
        quotaKey(snapshot) == quotaKey(fresh) ? fresh : snapshot,
    ]);
  }
}
