import 'package:riverpod_annotation/riverpod_annotation.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_recovery_metrics.dart';

part 'host_connection_health.g.dart';

class const HostConnectionHealth({
  final String phase = 'connecting',
  final String? transport,
  final String? error,
  final DateTime? nextRetryAt,
  final DateTime? connectedAt,
  final HostRecoveryMetrics diagnostics = const HostRecoveryMetrics(),
}) {
  HostConnectionHealth withDiagnostics(HostRecoveryMetrics value) =>
      HostConnectionHealth(
        phase: phase,
        transport: transport,
        error: error,
        nextRetryAt: nextRetryAt,
        connectedAt: connectedAt,
        diagnostics: value,
      );
}

@riverpod
class HostConnectionHealthController extends _$HostConnectionHealthController {
  @override
  HostConnectionHealth build(String hostId) => const HostConnectionHealth();
  void update(HostConnectionHealth health) => state = health;
}
