import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_dashboard_actions.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

const presence = AgentPresenceSummary(
  terminalSessionId: 'session-tab-1',
  workspaceId: 'workspace-1',
  tabId: 'tab-1',
  agentType: 'codex',
  state: 'working',
);

class _ObservedClient extends FakeTerminalClient
    implements
        MobileObservedTerminalTermination,
        MobileObservedTabRemoval,
        MobileVerifiedAgentInterruptClient {
  @override
  bool supportsVerifiedAgentInterrupt = true;

  @override
  Future<void> interruptObservedAgent(AgentPresenceSummary status) async {
    calls.add('interrupt-observed ${status.tabId}');
  }

  bool failTermination = false;

  @override
  Future<void> terminateObservedTerminal(WorkspaceTabSummary tab) async {
    calls.add('terminate-observed ${tab.id}');
    if (failTermination) throw StateError('Rejected termination');
  }

  @override
  Future<void> removeObservedTab(WorkspaceTabSummary tab) async {
    calls.add('remove-observed ${tab.id}');
  }
}

const activePresence = AgentPresenceSummary(
  terminalSessionId: 'session-tab-1',
  workspaceId: 'workspace-1',
  tabId: 'tab-1',
  agentType: 'codex',
  state: 'working',
  stateStartedAtRevision: '2026-12-04T01:02:03.123456789Z',
);

void main() {
  test(
    'interrupt verifies owner and does not close or attach Terminal',
    () async {
      final client = _ObservedClient()
        ..tabs = [fakeTab(id: 'tab-1', title: 'Codex')];
      addTearDown(client.dispose);
      await interruptDashboardAgent(
        terminalClient: client,
        presence: activePresence,
      );
      expect(client.calls, [
        'listTabs workspace-1',
        'interrupt-observed tab-1',
      ]);
      expect(client.writes, isEmpty);
      expect(client.attachments, isEmpty);
    },
  );

  test('interrupt rejects missing revision, wrong owner, moved tab and legacy host', () async {
    final client = _ObservedClient();
    addTearDown(client.dispose);
    await expectLater(
      interruptDashboardAgent(terminalClient: client, presence: presence),
      throwsStateError,
    );
    expect(client.calls, isEmpty);
    client.tabs = [fakeTab(id: 'tab-1', title: 'Codex', workspaceId: 'other')];
    await expectLater(
      interruptDashboardAgent(terminalClient: client, presence: activePresence),
      throwsStateError,
    );
    client.tabs = [
      const WorkspaceTabSummary(
        id: 'tab-1',
        workspaceId: 'workspace-1',
        kind: 'terminal',
        title: 'Codex',
        payload: {
          'terminalSessionId': 'session-tab-1',
          'lastTerminalTabTransfer': null,
        },
      ),
    ];
    await expectLater(
      interruptDashboardAgent(terminalClient: client, presence: activePresence),
      throwsStateError,
    );
    expect(client.calls, ['listTabs workspace-1', 'listTabs workspace-1']);
    client.supportsVerifiedAgentInterrupt = false;
    await expectLater(
      interruptDashboardAgent(terminalClient: client, presence: activePresence),
      throwsUnsupportedError,
    );
    expect(client.calls, hasLength(2));
  });

  test('exact identity required and duplicate candidates rejected', () {
    final target = fakeTab(id: 'tab-1', title: 'Codex');
    final moved = fakeTab(id: 'tab-1', title: 'Codex', workspaceId: 'other');
    expect(requireDashboardAgentTab([moved, target], presence), target);
    expect(() => requireDashboardAgentTab([moved], presence), throwsStateError);
    expect(
      () => requireDashboardAgentTab([target, target], presence),
      throwsStateError,
    );
    expect(
      () => requireDashboardAgentTab([
        fakeTab(id: 'tab-1', title: 'Codex', kind: 'editor'),
      ], presence),
      throwsStateError,
    );
  });

  test('close uses observed termination then observed removal', () async {
    final client = _ObservedClient()
      ..tabs = [fakeTab(id: 'tab-1', title: 'Codex')];
    addTearDown(client.dispose);
    await closeDashboardAgent(
      terminalClient: client,
      workspaceClient: client,
      presence: presence,
    );
    expect(client.calls, [
      'listTabs workspace-1',
      'terminate-observed tab-1',
      'remove-observed tab-1',
    ]);
  });

  test('termination rejection never deletes tab', () async {
    final client = _ObservedClient()
      ..tabs = [fakeTab(id: 'tab-1', title: 'Codex')]
      ..failTermination = true;
    addTearDown(client.dispose);
    await expectLater(
      closeDashboardAgent(
        terminalClient: client,
        workspaceClient: client,
        presence: presence,
      ),
      throwsStateError,
    );
    expect(client.calls, ['listTabs workspace-1', 'terminate-observed tab-1']);
  });

  test(
    'transfer evidence, including null receipt, requires attached view',
    () async {
      final client = _ObservedClient()
        ..tabs = [
          const WorkspaceTabSummary(
            id: 'tab-1',
            workspaceId: 'workspace-1',
            kind: 'terminal',
            title: 'Codex',
            payload: {
              'terminalSessionId': 'session-tab-1',
              'lastTerminalTabTransfer': null,
            },
          ),
        ];
      addTearDown(client.dispose);
      await expectLater(
        closeDashboardAgent(
          terminalClient: client,
          workspaceClient: client,
          presence: presence,
        ),
        throwsStateError,
      );
      expect(client.calls, ['listTabs workspace-1']);
    },
  );

  test('legacy clients cannot close through unguarded verbs', () async {
    final client = FakeTerminalClient();
    addTearDown(client.dispose);
    await expectLater(
      closeDashboardAgent(
        terminalClient: client,
        workspaceClient: client,
        presence: presence,
      ),
      throwsUnsupportedError,
    );
    expect(client.calls, isEmpty);
  });

  test('launch retry keeps identity and refuses legacy hosts', () async {
    final client = FakeTerminalClient()..launchFailuresRemaining = 1;
    addTearDown(client.dispose);
    final request = DashboardAgentLaunchRequest.create(
      workspaceId: 'workspace-1',
      profileId: 'profile-1',
      prompt: '  fix tests  ',
    );
    expect(request.prompt, 'fix tests');
    await expectLater(request.submit(client), throwsA(anything));
    await request.submit(client);
    expect(client.agentLaunchMutationIds, [
      request.mutationId,
      request.mutationId,
    ]);
    client.supportsIdempotentAgentProfileLaunch = false;
    await expectLater(request.submit(client), throwsUnsupportedError);
    expect(client.agentLaunchMutationIds, hasLength(2));
  });
}
