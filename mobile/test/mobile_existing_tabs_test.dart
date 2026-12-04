import 'dart:async';

import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_existing_tabs.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_view_prefs.dart';
import 'package:flutter_test/flutter_test.dart';

WorkspaceSummary workspace(
  String id, {
  String status = 'active',
  DateTime? archivedAt,
}) => WorkspaceSummary(
  id: id,
  projectId: 'p',
  name: 'Workspace $id',
  path: '/repo/$id',
  status: status,
  archivedAt: archivedAt,
);
WorkspaceTabSummary tab(
  String id,
  String workspaceId, {
  String? session,
  String kind = 'terminal',
  Map<String, Object?> extra = const {},
}) => WorkspaceTabSummary(
  id: id,
  workspaceId: workspaceId,
  title: 'Tab $id',
  kind: kind,
  payload: {'terminalSessionId': session ?? 'session-$id', ...extra},
);

WorkspaceSidebarSnapshot snapshot(
  List<WorkspaceSummary> workspaces, {
  List<AgentPresenceSummary> presence = const [],
}) => WorkspaceSidebarSnapshot(
  projects: const [ProjectSummary(id: 'p', name: 'Alera', repoPath: '/repo')],
  workspaces: workspaces,
  tags: const [],
  activity: const {},
  viewPrefs: const MobileViewPrefs(),
  confirmWorkspaceRemoval: true,
  agentPresence: presence,
);

void main() {
  test('catalog searches existing terminals, not unrelated tabs or archived workspaces', () async {
    final requested = <String>[];
    final result = await loadMobileExistingTabs(
      snapshot: snapshot(
        [
          workspace('a'),
          workspace('b'),
          workspace('old', archivedAt: DateTime.utc(2026)),
        ],
        presence: const [
          AgentPresenceSummary(
            terminalSessionId: 'session-live',
            workspaceId: 'a',
            tabId: 'live',
            agentType: 'codex',
            state: 'working',
          ),
        ],
      ),
      listTabs: (id) async {
        requested.add(id);
        return id == 'a'
            ? [
                tab('live', 'a'),
                tab('editor', 'a', kind: 'editor'),
                tab('wrong', 'b'),
              ]
            : [tab('saved', 'b')];
      },
      isCancelled: () => false,
    );
    expect(requested, unorderedEquals(['a', 'b']));
    expect(
      result.entries.map((entry) => entry.tab.id),
      unorderedEquals(['live', 'saved']),
    );
    expect(
      result.entries
          .where((entry) => entry.matches('alera codex'))
          .single
          .tab
          .id,
      'live',
    );
    expect(
      result.entries
          .where((entry) => entry.matches('workspace b saved'))
          .single
          .tab
          .id,
      'saved',
    );
  });

  test(
    'ambiguous identities and malformed transfer records are omitted',
    () async {
      final result = await loadMobileExistingTabs(
        snapshot: snapshot([workspace('a'), workspace('b')]),
        listTabs: (id) async => [
          tab('duplicate', id),
          tab('different-$id', id, session: 'shared'),
          tab('malformed-$id', id, extra: {'lastTerminalTabTransfer': null}),
          tab('unique-$id', id),
        ],
        isCancelled: () => false,
      );
      expect(
        result.entries.map((entry) => entry.tab.id),
        unorderedEquals(['unique-a', 'unique-b']),
      );
    },
  );

  test('workspace failures do not erase successful results', () async {
    final result = await loadMobileExistingTabs(
      snapshot: snapshot([workspace('a'), workspace('b')]),
      listTabs: (id) async {
        if (id == 'b') throw StateError('Offline');
        return [tab('live', 'a')];
      },
      isCancelled: () => false,
    );
    expect(result.entries.single.tab.id, 'live');
    expect(result.scannedWorkspaces, 1);
    expect(result.unavailableWorkspaces.single.id, 'b');
  });

  test(
    'at most four requests run together; cancelling stops new requests',
    () async {
      final gate = Completer<void>();
      var cancelled = false;
      var started = 0;
      var active = 0;
      var peak = 0;
      final pending = loadMobileExistingTabs(
        snapshot: snapshot(List.generate(20, (i) => workspace('$i'))),
        listTabs: (id) async {
          started++;
          active++;
          if (active > peak) peak = active;
          await gate.future;
          active--;
          return [tab('tab-$id', id)];
        },
        isCancelled: () => cancelled,
        concurrency: 20,
      );
      final assertion = expectLater(pending, throwsStateError);
      await Future<void>.delayed(Duration.zero);
      expect(started, 4);
      expect(peak, 4);
      cancelled = true;
      gate.complete();
      await assertion;
      expect(started, 4);
    },
  );

  test('opening revalidates workspace, session and transfer receipt', () {
    final observed = tab('target', 'a');
    final entry = MobileExistingTabEntry(
      workspace: workspace('a'),
      tab: observed,
      projectName: 'Alera',
    );
    expect(requireExistingTab([observed], entry), observed);
    expect(
      () => requireExistingTab([
        tab('target', 'a', session: 'replacement'),
      ], entry),
      throwsStateError,
    );
    expect(
      () => requireExistingTab([tab('target', 'b')], entry),
      throwsStateError,
    );
    expect(
      () => requireExistingTab([observed, observed], entry),
      throwsStateError,
    );
    expect(
      () => requireExistingTab([
        tab('target', 'a', extra: {'lastTerminalTabTransfer': null}),
      ], entry),
      throwsStateError,
    );
  });
}
