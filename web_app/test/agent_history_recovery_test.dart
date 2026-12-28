import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/agent_history_recovery.dart';
import 'package:flutter_test/flutter_test.dart';

final _source = MobileHistorySource(
  workspaceId: 'workspace',
  projectId: 'project',
  provider: 'claude',
  accountId: 'a' * 64,
  providerSessionId: '00000000-0000-4000-8000-000000000000',
);

class _Client extends Fake implements MobileRuntimeClient {
  bool open = false;
  bool allowed = true;
  bool fails = false;
  final requests = <MobileHistoryResumeRequest>[];

  MobileHistoryLocation get _location => .new(
    source: _source,
    tabId: 'tab',
    sessionId: 'session',
    conversationId: 'conversation',
  );

  @override
  Future<MobileHistoryAccess> loadHistoryAccess(String? workspaceId) async =>
      .new(
        deviceId: 'browser',
        enabled: true,
        pairedDevice: true,
        resumeEnabled: allowed,
      );
  @override
  Future<MobileHistoryLocation> locateAgentHistory(
    MobileHistorySource source,
  ) async => open ? _location : .new(source: source);
  @override
  Future<List<AgentProfileSummary>> listAgentProfiles() async => const [
    .new(id: 'claude-1', name: 'Claude', agentType: 'claude'),
    .new(id: 'codex-1', name: 'Codex', agentType: 'codex'),
  ];
  @override
  Future<MobileHistoryLocation> resumeAgentHistory(
    MobileHistoryResumeRequest request,
  ) async {
    requests.add(request);
    if (fails) throw StateError('The answer was lost.');
    return _location;
  }
}

void main() {
  late _Client client;
  late AgentHistoryRecovery recovery;
  var asked = 0;
  setUp(() {
    asked = 0;
    client = _Client();
    recovery = AgentHistoryRecovery(
      client: client,
      runtimeId: 'host',
      tracker: MobileHistoryResumeTracker(),
    );
  });
  Future<MobileHistoryLocation?> resume() => recovery.open(
    _source,
    choose: (profiles) async {
      asked++;
      return profiles.single;
    },
  );

  test('a session that is still open is shown, not started again', () async {
    client.open = true;
    expect((await resume())?.tabId, 'tab');
    expect((asked, client.requests.length), (0, 0));
  });

  test('only profiles of the same program are offered', () async {
    expect((await resume())?.tabId, 'tab');
    expect(client.requests.single.profileId, 'claude-1');
  });

  test('after a lost answer the same request is sent again', () async {
    client.fails = true;
    await expectLater(resume(), throwsStateError);
    client.fails = false;
    await resume();
    expect(asked, 1);
    expect(client.requests.first.mutationId, client.requests.last.mutationId);
  });

  test('nothing is started when the Host does not allow it', () async {
    client.allowed = false;
    await expectLater(resume(), throwsStateError);
    expect(client.requests, isEmpty);
  });
}
