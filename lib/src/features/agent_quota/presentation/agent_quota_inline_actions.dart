import 'package:alera/src/features/agent_quota/domain/agent_quota.dart';
import 'package:alera/src/features/agent_quota/domain/agent_quota_forecast.dart';
import 'package:flutter/widgets.dart';

typedef AgentQuotaActionBuilder = Widget Function({
  required String hostId,
  required AgentQuotaSnapshot snapshot,
  required bool compact,
});

/// Optional runtime controls supplied by the native feature wrapper.
class const AgentQuotaInlineActions({
  final AgentQuotaActionBuilder? codexReset,
  final AgentQuotaActionBuilder? claudeTui,
  final AgentQuotaActionBuilder? accountSwitch,
  final AgentQuotaActionBuilder? apiEquivalentCost,
  final Future<AgentQuotaHistory> Function(
    String hostId,
    AgentQuotaSnapshot snapshot,
    AgentQuotaForecast forecast,
  )?
  forecastHistory,
}) {
  Future<AgentQuotaHistory> Function(AgentQuotaForecast forecast)?
  historyLoader(String hostId, AgentQuotaSnapshot snapshot) {
    final load = forecastHistory;
    return load == null ? null : (forecast) => load(hostId, snapshot, forecast);
  }

  Widget buildAccountSwitch({
    required String hostId,
    required AgentQuotaSnapshot snapshot,
  }) =>
      accountSwitch?.call(hostId: hostId, snapshot: snapshot, compact: false) ??
      const SizedBox.shrink();

  Widget buildCodexReset({
    required String hostId,
    required AgentQuotaSnapshot snapshot,
    bool compact = false,
  }) =>
      codexReset?.call(hostId: hostId, snapshot: snapshot, compact: compact) ??
      const SizedBox.shrink();

  Widget buildApiEquivalentCost({
    required String hostId,
    required AgentQuotaSnapshot snapshot,
  }) =>
      apiEquivalentCost?.call(
        hostId: hostId,
        snapshot: snapshot,
        compact: false,
      ) ??
      const SizedBox.shrink();

  Widget buildClaudeTui({
    required String hostId,
    required AgentQuotaSnapshot snapshot,
  }) =>
      claudeTui?.call(hostId: hostId, snapshot: snapshot, compact: false) ??
      const SizedBox.shrink();
}
