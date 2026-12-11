import 'dart:async';

import 'package:alera/src/features/orchestration/domain/run_execution_policy.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';

class RuntimeRunPolicyRepository(
  final RuntimeHostClient _client, {
  final Future<void> Function()? beforeAccess,
}) {
  /// Runs the app can review, newest first. Only runs that actually carry a
  /// plan are returned: a run without one needs no decision.
  Future<List<RunExecutionPolicy>> listPolicies() async {
    await beforeAccess?.call();
    final payload = await _client.runtimeRequest(
      'orchestration.runList',
      const <String, Object?>{'policySummaries': true},
    );
    final runs = payload is Map ? payload['items'] : null;
    if (runs is! List) {
      return const <RunExecutionPolicy>[];
    }
    // A current Host returns complete policy snapshots in one response.
    // Do not infer support from an empty list: the explicit kind also
    // distinguishes an older Host's unchanged full-run response.
    if (payload is Map && payload['kind'] == 'runPolicies') {
      return <RunExecutionPolicy>[
        for (final run in runs)
          if (run is Map)
            RunExecutionPolicy.fromJson(Map<String, Object?>.from(run)),
      ].where((policy) => policy.hasPolicy).toList();
    }
    final policies = <RunExecutionPolicy>[];
    for (final run in runs) {
      if (run is! Map) {
        continue;
      }
      final runId = run['id'];
      if (runId is! String || runId.isEmpty) {
        continue;
      }
      final policy = await showPolicy(runId);
      if (policy.hasPolicy) {
        policies.add(policy);
      }
    }
    return policies;
  }

  Future<RunExecutionPolicy> showPolicy(String runId) async {
    await beforeAccess?.call();
    final payload = await _client.runtimeRequest(
      'orchestration.runPolicyShow',
      <String, Object?>{'run': runId},
    );
    return RunExecutionPolicy.fromJson(_mapFromPayload(payload));
  }

  Future<RunExecutionPolicy> approve(String runId) async {
    await beforeAccess?.call();
    final payload = await _client.runtimeRequest(
      'orchestration.runPolicyApprove',
      <String, Object?>{'run': runId, 'actor': 'app'},
    );
    return RunExecutionPolicy.fromJson(_mapFromPayload(payload));
  }

  Future<RunExecutionPolicy> reject(String runId, String reason) async {
    await beforeAccess?.call();
    final payload = await _client.runtimeRequest(
      'orchestration.runPolicyReject',
      <String, Object?>{'run': runId, 'reason': reason, 'actor': 'app'},
    );
    return RunExecutionPolicy.fromJson(_mapFromPayload(payload));
  }
}

Map<String, Object?> _mapFromPayload(Object? payload) {
  if (payload is Map) {
    return Map<String, Object?>.from(payload);
  }
  throw const FormatException(
    'Runtime run policy payload must be a JSON object.',
  );
}
