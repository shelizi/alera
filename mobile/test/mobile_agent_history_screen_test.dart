import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_history.dart';
import 'package:alera_mobile/src/features/runtime/domain/agent_profile_summary.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_history_recovery_screen.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_view_prefs.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_history_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

class _HistoryClient extends FakeTerminalClient
    implements MobileAgentHistoryClient, MobileAgentHistoryRecoveryClient {
  bool allowed = true;
  bool resumeAllowed = true;
  bool found = false;
  bool failFirst = false;
  final resumeRequests = <MobileHistoryResumeRequest>[];

  @override
  bool get supportsAgentHistoryRecovery => true;

  @override
  Future<List<AgentProfileSummary>> listAgentProfiles() async => const [
    AgentProfileSummary(id: 'codex-profile', name: 'Codex', agentType: 'codex'),
    AgentProfileSummary(
      id: 'claude-profile',
      name: 'Claude',
      agentType: 'claude',
    ),
  ];

  @override
  Future<MobileHistoryLocation> locateAgentHistory(
    MobileHistorySource source,
  ) async => found
      ? MobileHistoryLocation(
          source: source,
          tabId: 'saved-tab',
          sessionId: 'saved-session',
          conversationId: 'activation',
        )
      : MobileHistoryLocation(source: source);

  @override
  Future<MobileHistoryLocation> resumeAgentHistory(
    MobileHistoryResumeRequest request,
  ) async {
    resumeRequests.add(request);
    if (failFirst && resumeRequests.length == 1) {
      throw StateError('lost acknowledgement');
    }
    found = true;
    return locateAgentHistory(request.source);
  }

  final source = MobileHistorySource(
    workspaceId: 'ws',
    projectId: 'p',
    provider: 'codex',
    accountId: 'a' * 64,
    providerSessionId: '550e8400-e29b-41d4-a716-446655440001',
  );

  @override
  bool get supportsAgentHistory => true;

  @override
  Future<WorkspaceSidebarSnapshot> workspaceSidebarSnapshot() async =>
      const WorkspaceSidebarSnapshot(
        projects: [ProjectSummary(id: 'p', name: 'Project', repoPath: '/repo')],
        workspaces: [
          WorkspaceSummary(
            id: 'ws',
            projectId: 'p',
            name: 'Main',
            path: '/repo',
          ),
        ],
        tags: [],
        activity: {},
        viewPrefs: MobileViewPrefs(),
        confirmWorkspaceRemoval: true,
      );

  @override
  Future<MobileHistoryAccess> loadHistoryAccess(String? workspaceId) async =>
      MobileHistoryAccess(
        workspaceId: workspaceId,
        deviceId: 'phone',
        enabled: allowed,
        resumeEnabled: resumeAllowed,
        pairedDevice: true,
      );

  @override
  Future<MobileHistorySearchResult> searchAgentHistory({
    String? workspaceId,
    required String text,
    String? provider,
  }) async {
    calls.add('search $workspaceId $text $provider');
    return MobileHistorySearchResult(
      workspaceId: workspaceId,
      items: [
        MobileHistoryHit(
          source: source,
          title: 'Runtime fix',
          goal: 'Repair UI',
        ),
      ],
    );
  }

  @override
  Future<MobileHistoryPage> previewAgentHistory(
    MobileHistorySource source, {
    int? before,
  }) async {
    calls.add('preview ${source.providerSessionId} $before');
    return MobileHistoryPage(
      source: source,
      messages: [
        MobileHistoryMessage(
          role: before == null ? 'assistant' : 'user',
          text: before == null ? 'Latest answer' : 'Earlier question',
        ),
      ],
      nextBefore: before == null ? 100 : null,
    );
  }
}

void main() {
  testWidgets(
    'paired device can resume and retries identical mutation after lookup',
    (tester) async {
      final client = _HistoryClient()
        ..allowed = true
        ..failFirst = true;
      addTearDown(client.dispose);
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            workspaceClientProvider('host').overrideWith((ref) async => client),
          ],
          child: MaterialApp(
            home: MobileAgentHistoryRecoveryScreen(
              hostId: 'host',
              source: client.source,
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('Resume exact session'), findsOneWidget);
      await tester.tap(find.text('Resume exact session'));
      await tester.pumpAndSettle();
      expect(client.resumeRequests, isEmpty);
      await tester.tap(find.text('Resume'));
      await tester.pumpAndSettle();
      expect(client.resumeRequests, hasLength(1));
      expect(client.resumeRequests.single.profileId, 'codex-profile');
      await tester.tap(find.byTooltip('Locate existing Tab'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Retry same resume'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Retry'));
      await tester.pumpAndSettle();
      expect(client.resumeRequests, hasLength(2));
      expect(
        client.resumeRequests.first.mutationId,
        client.resumeRequests.last.mutationId,
      );
      expect(find.text('Find existing Tab'), findsOneWidget);
      expect(find.text('Resume exact session'), findsNothing);
      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pump();
    },
  );

  testWidgets(
    'paired history searches all workspaces and directly opens read-only pages',
    (tester) async {
      final client = _HistoryClient();
      addTearDown(client.dispose);
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            workspaceClientProvider('host').overrideWith((ref) async => client),
          ],
          child: const MaterialApp(
            home: MobileAgentHistoryScreen(hostId: 'host'),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('All workspaces'), findsOneWidget);
      expect(find.text('Search history'), findsOneWidget);
      await tester.enterText(find.byType(TextField).last, 'repair');
      await tester.pumpAndSettle();
      await tester.tap(find.text('Search history'));
      await tester.pumpAndSettle();
      expect(client.calls, contains('search null repair null'));
      await tester.tap(find.text('Runtime fix'));
      await tester.pumpAndSettle();
      expect(
        client.calls.where((call) => call.startsWith('preview ')),
        hasLength(1),
      );
      expect(find.text('Latest answer'), findsOneWidget);
      await tester.tap(find.text('Load older messages'));
      await tester.pumpAndSettle();
      expect(find.text('Earlier question'), findsOneWidget);
      expect(find.text('Latest answer'), findsOneWidget);
      expect(find.text('Load older messages'), findsNothing);
      expect(
        client.calls.where((call) => call.startsWith('preview ')).length,
        2,
      );
      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pump();
    },
  );
}
