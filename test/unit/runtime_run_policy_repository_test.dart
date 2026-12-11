import 'package:alera/src/features/orchestration/domain/run_execution_policy.dart';
import 'package:alera/src/features/orchestration/infra/runtime_run_policy_repository.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:flutter_test/flutter_test.dart';

Map<String, Object?> _policy(String id, String status) => <String, Object?>{
  'runId': id,
  'workspaceId': 'w1',
  'status': status,
  'blocksDispatch': status == 'draft',
  'policy': <String, Object?>{
    'stallPolicy': 'wait',
    'stages': <Object?>[
      <String, Object?>{'id': 'impl', 'profile': 'Codex'},
    ],
  },
  'updatedAt': '2026-11-25T00:00:00Z',
};

class _Client implements RuntimeHostClient {
  _Client(this.listResponse);

  final Object? listResponse;
  final requests = <(String, Map<String, Object?>)>[];
  final details = <String, Object?>{};

  @override
  Stream<RuntimeHostEvent> get runtimeEvents => const Stream.empty();

  @override
  Future<Object?> runtimeRequest(
    String type, [
    Map<String, Object?> payload = const <String, Object?>{},
    Duration? timeout,
  ]) async {
    requests.add((type, payload));
    if (type == 'orchestration.runList') return listResponse;
    if (type == 'orchestration.runPolicyShow') return details[payload['run']];
    throw StateError('Unexpected request: $type');
  }
}

void main() {
  test(
    'review snapshots use one request and preserve detail semantics',
    () async {
      final client = _Client(<String, Object?>{
        'kind': 'runPolicies',
        'items': <Object?>[
          _policy('draft', 'draft'),
          _policy('approved', 'approved'),
          _policy('rejected', 'rejected'),
          _policy('none', 'none'),
          'invalid entry',
        ],
      });
      var accesses = 0;
      final repo = RuntimeRunPolicyRepository(
        client,
        beforeAccess: () async {
          accesses++;
        },
      );
      final policies = await repo.listPolicies();
      expect(policies.map((p) => p.runId), ['draft', 'approved', 'rejected']);
      expect(policies.map((p) => p.status), [
        RunPolicyStatus.draft,
        RunPolicyStatus.approved,
        RunPolicyStatus.rejected,
      ]);
      expect(policies.first.stages.single.profile, 'Codex');
      expect(policies.first.stallPolicy, 'wait');
      expect(policies.first.blocksDispatch, isTrue);
      expect(policies.first.updatedAt, DateTime.utc(2026, 11, 25));
      expect(client.requests.map((request) => request.$1), [
        'orchestration.runList',
      ]);
      expect(client.requests.map((request) => request.$2), [
        <String, Object?>{'policySummaries': true},
      ]);
      expect(accesses, 1);
    },
  );

  test(
    'legacy Host response falls back to its original show requests',
    () async {
      final client = _Client(<String, Object?>{
        'kind': 'runs',
        'items': <Object?>[
          <String, Object?>{'id': 'old-no-policy'},
          <String, Object?>{'id': 'old-review'},
          <String, Object?>{'id': ''},
          42,
        ],
      });
      client.details['old-no-policy'] = _policy('old-no-policy', 'none');
      client.details['old-review'] = _policy('old-review', 'approved');
      final policies = await RuntimeRunPolicyRepository(client).listPolicies();
      expect(policies.single.runId, 'old-review');
      expect(client.requests.map((request) => request.$1), [
        'orchestration.runList',
        'orchestration.runPolicyShow',
        'orchestration.runPolicyShow',
      ]);
      expect(client.requests.map((request) => request.$2), [
        <String, Object?>{'policySummaries': true},
        <String, Object?>{'run': 'old-no-policy'},
        <String, Object?>{'run': 'old-review'},
      ]);
    },
  );

  test(
    'empty current summary never requests a second list or detail',
    () async {
      final client = _Client(<String, Object?>{
        'kind': 'runPolicies',
        'items': <Object?>[],
      });
      expect(await RuntimeRunPolicyRepository(client).listPolicies(), isEmpty);
      expect(client.requests.length, 1);
    },
  );
}
