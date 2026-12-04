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
    implements MobileObservedTerminalTermination, MobileObservedTabRemoval {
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

void main() {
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
