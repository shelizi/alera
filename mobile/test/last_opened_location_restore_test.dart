import 'dart:async';

import 'package:alera_mobile/src/app/alera_mobile_app.dart';
import 'package:alera_mobile/src/app/navigation/last_opened_location.dart';
import 'package:alera_mobile/src/app/navigation/last_opened_location_coordinator.dart';
import 'package:alera_mobile/src/app/navigation/last_opened_location_store.dart';
import 'package:alera_mobile/src/features/accounts/application/cloud_account_providers.dart';
import 'package:alera_mobile/src/features/hosts/application/host_providers.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/hosts/presentation/host_list_screen.dart';
import 'package:alera_mobile/src/features/push_notifications/application/pending_push_intent_controller.dart';
import 'package:alera_mobile/src/features/push_notifications/domain/push_navigation_intent.dart';
import 'package:alera_mobile/src/features/quotas/application/agent_quota_controller.dart';
import 'package:alera_mobile/src/features/quotas/domain/quota_snapshot.dart';
import 'package:alera_mobile/src/features/quotas/presentation/agent_quotas_screen.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_view_prefs.dart';
import 'package:alera_mobile/src/features/workbench/presentation/runtime_workspaces_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';
import 'support/memory_cloud_account_repository.dart';
import 'support/memory_host_repository.dart';

final _host = PairedHostProfile(
  id: 'host-1',
  displayName: 'Example Host',
  endpoint: 'ws://127.0.0.1:6768',
  runtimeId: 'host-1',
  deviceId: 'phone-1',
  pairedAt: DateTime.utc(2026),
);

const _project = ProjectSummary(
  id: 'project-1',
  name: 'Example Project',
  repoPath: '/repo',
);

const _workspace = WorkspaceSummary(
  id: 'workspace-1',
  projectId: 'project-1',
  name: 'Feature Branch',
  path: '/repo',
);

class _FakeLocationStore implements LastOpenedLocationStore {
  _FakeLocationStore([this.stored]);

  LastOpenedLocation? stored;

  @override
  Future<LastOpenedLocation?> load() async => stored;

  @override
  Future<void> save(LastOpenedLocation location) async {
    stored = location;
  }

  @override
  Future<void> clear() async {
    stored = null;
  }
}

class _OfflineHostConnection extends HostConnectionController {
  @override
  Future<MobileRuntimeClient> build(String hostId) async =>
      throw UnsupportedError('Offline in test');
}

class _RestoreWorkspaceClient extends FakeTerminalClient {
  _RestoreWorkspaceClient({
    this.workspaces = const <WorkspaceSummary>[_workspace],
  });

  List<WorkspaceSummary> workspaces;
  Completer<List<WorkspaceSummary>>? delayedWorkspaces;
  Object? workspacesError;

  @override
  Future<List<WorkspaceSummary>> listWorkspaces() async {
    if (workspacesError != null) {
      throw workspacesError!;
    }
    return delayedWorkspaces?.future ?? workspaces;
  }

  @override
  Future<WorkspaceSidebarSnapshot> workspaceSidebarSnapshot() async {
    return WorkspaceSidebarSnapshot(
      projects: const <ProjectSummary>[_project],
      workspaces: workspaces,
      tags: const [],
      activity: const {},
      viewPrefs: const MobileViewPrefs(),
      confirmWorkspaceRemoval: true,
    );
  }
}

class _FakeQuotas extends AgentQuotaController {
  @override
  Future<QuotaSnapshotState> build(String hostId) async {
    return QuotaSnapshotState(
      snapshots: const [],
      environment: const {},
      fetchedAt: DateTime.utc(2026),
    );
  }
}

Future<void> _pumpApp(
  WidgetTester tester, {
  required MemoryHostRepository hostRepository,
  required LastOpenedLocationStore locationStore,
  required _RestoreWorkspaceClient client,
  PushNavigationIntent? initialPushIntent,
}) async {
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        hostRepositoryProvider.overrideWithValue(hostRepository),
        cloudAccountRepositoryProvider.overrideWithValue(
          MemoryCloudAccountRepository(),
        ),
        lastOpenedLocationStoreProvider.overrideWithValue(locationStore),
        hostConnectionControllerProvider.overrideWith2(
          (_) => _OfflineHostConnection(),
        ),
        workspaceClientProvider(_host.id).overrideWith((_) async => client),
        terminalClientProvider(_host.id).overrideWith((_) async => client),
        agentQuotaControllerProvider.overrideWith2((_) => _FakeQuotas()),
        if (initialPushIntent != null)
          pendingPushIntentControllerProvider.overrideWith(
            () => _PresetPushIntent(initialPushIntent),
          ),
      ],
      child: const AleraMobileApp(),
    ),
  );
}

class _PresetPushIntent extends PendingPushIntentController {
  _PresetPushIntent(this._intent);
  final PushNavigationIntent _intent;

  @override
  PushNavigationIntent? build() => _intent;
}

void main() {
  testWidgets('restores host section, workspace, and tab then clears on back', (
    tester,
  ) async {
    final hostRepo = MemoryHostRepository();
    await hostRepo.savePairedHost(_host, 'token');
    final client = _RestoreWorkspaceClient()
      ..tabs = <WorkspaceTabSummary>[
        fakeTab(id: 'tab-1', title: 'Shell 1'),
        fakeTab(id: 'tab-2', title: 'Shell 2'),
      ];
    addTearDown(client.dispose);
    final store = _FakeLocationStore(
      const LastOpenedLocation(
        hostId: 'host-1',
        runtimeId: 'host-1',
        section: MobileHostSection.quotas,
        workspaceId: 'workspace-1',
        tabId: 'tab-2',
      ),
    );

    await _pumpApp(
      tester,
      hostRepository: hostRepo,
      locationStore: store,
      client: client,
    );
    await tester.pumpAndSettle();

    final tabsScreen = tester.widget<WorkspaceTabsScreen>(
      find.byType(WorkspaceTabsScreen),
    );
    expect(tabsScreen.hostId, 'host-1');
    expect(tabsScreen.workspace.id, 'workspace-1');
    expect(tabsScreen.initialTabId, 'tab-2');
    expect(store.stored?.tabId, 'tab-2');

    final navigator = tester.state<NavigatorState>(find.byType(Navigator));
    navigator.pop();
    await tester.pumpAndSettle();

    expect(find.byType(WorkspaceTabsScreen), findsNothing);
    expect(find.byType(RuntimeWorkspacesScreen), findsOneWidget);
    expect(find.byType(AgentQuotasScreen), findsOneWidget);
    expect(
      store.stored,
      const LastOpenedLocation(
        hostId: 'host-1',
        runtimeId: 'host-1',
        section: MobileHostSection.quotas,
      ),
    );

    navigator.pop();
    await tester.pumpAndSettle();

    expect(find.byType(RuntimeWorkspacesScreen), findsNothing);
    expect(find.byType(HostListScreen), findsOneWidget);
    expect(store.stored, isNull);
  });

  testWidgets('falls back to host section and clears deleted workspace', (
    tester,
  ) async {
    final hostRepo = MemoryHostRepository();
    await hostRepo.savePairedHost(_host, 'token');
    final client = _RestoreWorkspaceClient(workspaces: const []);
    addTearDown(client.dispose);
    final store = _FakeLocationStore(
      const LastOpenedLocation(
        hostId: 'host-1',
        runtimeId: 'host-1',
        section: MobileHostSection.quotas,
        workspaceId: 'deleted-workspace',
        tabId: 'tab-9',
      ),
    );

    await _pumpApp(
      tester,
      hostRepository: hostRepo,
      locationStore: store,
      client: client,
    );
    await tester.pumpAndSettle();

    expect(find.byType(WorkspaceTabsScreen), findsNothing);
    expect(find.byType(RuntimeWorkspacesScreen), findsOneWidget);
    expect(find.byType(AgentQuotasScreen), findsOneWidget);
    expect(find.text('The workspace is no longer available'), findsOneWidget);
    expect(
      store.stored,
      const LastOpenedLocation(
        hostId: 'host-1',
        runtimeId: 'host-1',
        section: MobileHostSection.quotas,
      ),
    );
  });

  testWidgets('keeps saved workspace when host is unavailable', (tester) async {
    final hostRepo = MemoryHostRepository();
    await hostRepo.savePairedHost(_host, 'token');
    final client = _RestoreWorkspaceClient()
      ..workspacesError = StateError('offline');
    addTearDown(client.dispose);
    const saved = LastOpenedLocation(
      hostId: 'host-1',
      runtimeId: 'host-1',
      section: MobileHostSection.quotas,
      workspaceId: 'workspace-1',
      tabId: 'tab-2',
    );
    final store = _FakeLocationStore(saved);

    await _pumpApp(
      tester,
      hostRepository: hostRepo,
      locationStore: store,
      client: client,
    );
    await tester.pumpAndSettle();

    expect(find.byType(WorkspaceTabsScreen), findsNothing);
    expect(find.byType(RuntimeWorkspacesScreen), findsOneWidget);
    expect(
      find.text(
        'Could not reopen your last workspace while the host is unavailable',
      ),
      findsOneWidget,
    );
    expect(store.stored, saved);
  });

  testWidgets('cancels workspace restore if user switches section', (
    tester,
  ) async {
    final hostRepo = MemoryHostRepository();
    await hostRepo.savePairedHost(_host, 'token');
    final client = _RestoreWorkspaceClient()
      ..delayedWorkspaces = Completer<List<WorkspaceSummary>>();
    addTearDown(client.dispose);
    final store = _FakeLocationStore(
      const LastOpenedLocation(
        hostId: 'host-1',
        runtimeId: 'host-1',
        section: MobileHostSection.workspaces,
        workspaceId: 'workspace-1',
        tabId: 'tab-2',
      ),
    );

    await _pumpApp(
      tester,
      hostRepository: hostRepo,
      locationStore: store,
      client: client,
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 350));
    expect(find.byType(RuntimeWorkspacesScreen), findsOneWidget);

    await tester.tap(find.byKey(const ValueKey('host-section-quotas')));
    await tester.pumpAndSettle();

    client.delayedWorkspaces!.complete(const <WorkspaceSummary>[_workspace]);
    await tester.pumpAndSettle();

    expect(find.byType(WorkspaceTabsScreen), findsNothing);
    expect(find.byType(AgentQuotasScreen), findsOneWidget);
    expect(
      store.stored,
      const LastOpenedLocation(
        hostId: 'host-1',
        runtimeId: 'host-1',
        section: MobileHostSection.quotas,
      ),
    );
  });

  testWidgets('skips restore when a push intent is already pending', (
    tester,
  ) async {
    final hostRepo = MemoryHostRepository();
    await hostRepo.savePairedHost(_host, 'token');
    final client = _RestoreWorkspaceClient();
    addTearDown(client.dispose);
    final store = _FakeLocationStore(
      const LastOpenedLocation(
        hostId: 'host-1',
        runtimeId: 'host-1',
        section: MobileHostSection.quotas,
      ),
    );

    await _pumpApp(
      tester,
      hostRepository: hostRepo,
      locationStore: store,
      client: client,
      initialPushIntent: const PushNavigationIntent(
        runtimeId: 'host-1',
        eventKind: PushEventKind.terminalExit,
      ),
    );
    await tester.pumpAndSettle();

    expect(find.byType(AgentQuotasScreen), findsNothing);
    final screen = tester.widget<RuntimeWorkspacesScreen>(
      find.byType(RuntimeWorkspacesScreen),
    );
    expect(screen.initialSection, MobileHostSection.workspaces);
  });

  testWidgets('stays on host list when saved host is missing', (tester) async {
    final hostRepo = MemoryHostRepository();
    await hostRepo.savePairedHost(_host, 'token');
    final client = _RestoreWorkspaceClient();
    addTearDown(client.dispose);
    final store = _FakeLocationStore(
      const LastOpenedLocation(
        hostId: 'missing-host',
        runtimeId: 'missing-host',
        section: MobileHostSection.workspaces,
      ),
    );

    await _pumpApp(
      tester,
      hostRepository: hostRepo,
      locationStore: store,
      client: client,
    );
    await tester.pumpAndSettle();

    expect(find.byType(RuntimeWorkspacesScreen), findsNothing);
    expect(find.byType(HostListScreen), findsOneWidget);
  });
}
