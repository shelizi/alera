import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_history.dart';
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
    implements MobileAgentHistoryClient {
  bool allowed = false;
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
  Future<MobileHistoryAccess> loadHistoryAccess(String workspaceId) async =>
      MobileHistoryAccess(
        workspaceId: workspaceId,
        deviceId: 'phone',
        enabled: allowed,
        expiresAt: allowed
            ? DateTime.now().add(const Duration(hours: 1))
            : null,
      );

  @override
  Future<MobileHistorySearchResult> searchAgentHistory({
    required String workspaceId,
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
    'history requires local grant and explicit consent, then opens read-only pages',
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
      await tester.tap(find.text('Select Workspace'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Project / Main').last);
      await tester.pumpAndSettle();
      expect(find.text('Search history'), findsNothing);
      expect(find.text('Device ID: phone\nWorkspace ID: ws'), findsOneWidget);
      client.allowed = true;
      await tester.tap(find.byTooltip('Refresh history access'));
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextField).last, 'repair');
      await tester.pumpAndSettle();
      await tester.tap(find.text('Search history'));
      await tester.pumpAndSettle();
      expect(client.calls.where((call) => call.startsWith('search ')), isEmpty);
      await tester.tap(find.text('Search').last);
      await tester.pumpAndSettle();
      expect(client.calls, contains('search ws repair null'));
      await tester.tap(find.text('Runtime fix'));
      await tester.pumpAndSettle();
      expect(
        client.calls.where((call) => call.startsWith('preview ')),
        isEmpty,
      );
      await tester.tap(find.text('Preview').last);
      await tester.pumpAndSettle();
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
