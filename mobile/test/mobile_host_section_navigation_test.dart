import 'dart:async';

import 'package:alera_mobile/src/features/workbench/presentation/mobile_offline_list_notice.dart';
import 'package:alera_mobile/src/app/app_navigation.dart';
import 'package:alera_mobile/src/app/edge_back_navigation.dart';
import 'package:alera_mobile/src/app/navigation/last_opened_location.dart';
import 'package:alera_mobile/src/app/theme/alera_theme.dart';
import 'package:alera_mobile/src/features/accounts/application/cloud_account_providers.dart';
import 'package:alera_mobile/src/features/hosts/application/host_providers.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_page.dart';
import 'package:alera_mobile/src/features/projects/application/projects_controller.dart';
import 'package:alera_mobile/src/features/projects/presentation/projects_screen.dart';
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
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_dashboard_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_existing_tab_row.dart';
import 'package:alera_mobile/src/features/workbench/presentation/runtime_workspaces_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';
import 'support/memory_cloud_account_repository.dart';
import 'support/memory_host_repository.dart';

const _workspace = WorkspaceSummary(
  id: 'workspace-1',
  projectId: 'p',
  name: 'Needle workspace',
  path: '/repo',
);
const _project = ProjectSummary(
  id: 'p',
  name: 'Example project',
  repoPath: '/repo',
);

class _CatalogClient extends FakeTerminalClient {
  int catalogReads = 0;
  Completer<List<WorkspaceTabSummary>>? delayed;
  final entries = List.generate(
    80,
    (i) => fakeTab(
      id: 'tab-${i.toString().padLeft(3, '0')}',
      title: 'Needle terminal $i',
    ),
  );

  @override
  Future<WorkspaceSidebarSnapshot> workspaceSidebarSnapshot() async {
    catalogReads++;
    return const WorkspaceSidebarSnapshot(
      projects: [_project],
      workspaces: [_workspace],
      tags: [],
      activity: {},
      viewPrefs: MobileViewPrefs(),
      confirmWorkspaceRemoval: true,
    );
  }

  @override
  Future<List<WorkspaceTabSummary>> listTabs(String workspaceId) async {
    calls.add('listTabs $workspaceId');
    return delayed?.future ?? entries;
  }
}

class _Offline extends HostConnectionController {
  @override
  Future<MobileRuntimeClient> build(String hostId) async =>
      throw UnsupportedError('Offline in test');
}

class _Projects extends ProjectsController {
  int loads = 0;
  @override
  Future<ProjectManagementSnapshot> build(String hostId) async {
    loads++;
    return ProjectManagementSnapshot(
      projects: [
        _project,
        for (var i = 1; i < 60; i++)
          ProjectSummary(
            id: 'project-$i',
            name: 'Project $i',
            repoPath: '/repo/$i',
          ),
      ],
      cloneJobs: const [],
      supported: true,
    );
  }
}

class _Quotas extends AgentQuotaController {
  int loads = 0;
  @override
  Future<QuotaSnapshotState> build(String hostId) async {
    loads++;
    return QuotaSnapshotState(
      snapshots: [],
      environment: {},
      fetchedAt: DateTime.utc(2026),
    );
  }
}

void main() {
  testWidgets('workspaces and Agents stay while offline and update after', (
    tester,
  ) async {
    final host = PairedHostProfile(
      id: 'host',
      displayName: 'Example Host',
      endpoint: 'ws://127.0.0.1:6768',
      runtimeId: 'host',
      deviceId: 'phone',
      pairedAt: DateTime.utc(2026),
    );
    final repository = MemoryHostRepository();
    await repository.savePairedHost(host, 'test-token');
    final client = _CatalogClient();
    addTearDown(client.dispose);
    var online = true;
    final container = ProviderContainer(
      retry: (_, _) => null,
      overrides: [
        hostRepositoryProvider.overrideWithValue(repository),
        cloudAccountRepositoryProvider.overrideWithValue(
          MemoryCloudAccountRepository(),
        ),
        hostConnectionControllerProvider.overrideWith2((_) => _Offline()),
        workspaceClientProvider(host.id).overrideWith(
          (ref) async => online ? client : throw StateError('offline'),
        ),
        terminalClientProvider(host.id).overrideWith((ref) async => client),
      ],
    );
    addTearDown(container.dispose);
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: MaterialApp(
          theme: buildAleraMobileDarkTheme(),
          home: RuntimeWorkspacesScreen(
            host: host,
            initialSection: MobileHostSection.workspaces,
          ),
        ),
      ),
    );
    Future<void> settle() async {
      for (var i = 0; i < 20; i++) {
        await tester.pump(const Duration(milliseconds: 50));
      }
    }

    await settle();
    final notice = find.byType(MobileOfflineListNotice);
    await tester.tap(find.byKey(const ValueKey('host-section-agents')));
    await settle();
    await tester.tap(find.byKey(const ValueKey('host-section-workspaces')));
    await settle();
    expect(find.text('Needle workspace'), findsWidgets);
    expect(notice, findsNothing);
    final reads = client.catalogReads;

    online = false;
    container.invalidate(workspaceClientProvider(host.id));
    await settle();
    expect(find.text('Needle workspace'), findsWidgets);
    expect(notice, findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('host-section-agents')));
    await settle();
    expect(find.byType(MobileAgentDashboardScreen), findsOneWidget);
    expect(find.text('Dashboard unavailable'), findsNothing);
    expect(notice, findsOneWidget);

    online = true;
    container.invalidate(workspaceClientProvider(host.id));
    await settle();
    expect(notice, findsNothing);
    expect(client.catalogReads, greaterThan(reads));
    await tester.pumpWidget(const SizedBox.shrink());
    await settle();
  });

  testWidgets(
    'four lazy Host sections and project management support swipe and back',
    (tester) async {
      tester.view.physicalSize = const Size(320, 720);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final host = PairedHostProfile(
        id: 'host',
        displayName: 'Example Host',
        endpoint: 'ws://127.0.0.1:6768',
        runtimeId: 'host',
        deviceId: 'phone',
        pairedAt: DateTime.utc(2026),
      );
      final repository = MemoryHostRepository();
      await repository.savePairedHost(host, 'test-token');
      final client = _CatalogClient();
      addTearDown(client.dispose);
      final projects = _Projects();
      final quotas = _Quotas();
      final navigator = GlobalKey<NavigatorState>();
      final observer = AleraRouteObserver();
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            hostRepositoryProvider.overrideWithValue(repository),
            cloudAccountRepositoryProvider.overrideWithValue(
              MemoryCloudAccountRepository(),
            ),
            hostConnectionControllerProvider.overrideWith2((_) => _Offline()),
            workspaceClientProvider(host.id)
                .overrideWith((ref) async => client),
            terminalClientProvider(host.id).overrideWith((ref) async => client),
            projectsControllerProvider.overrideWith2((_) => projects),
            agentQuotaControllerProvider.overrideWith2((_) => quotas),
          ],
          child: MaterialApp(
            navigatorKey: navigator,
            navigatorObservers: [observer],
            theme: buildAleraMobileDarkTheme().copyWith(
              platform: TargetPlatform.android,
            ),
            builder: (context, child) => MediaQuery(
              data: MediaQuery.of(context).copyWith(
                systemGestureInsets: const EdgeInsets.symmetric(horizontal: 24),
              ),
              child: AleraEdgeBackNavigation(
                navigatorKey: navigator,
                routeObserver: observer,
                child: child!,
              ),
            ),
            home: const Scaffold(body: Center(child: Text('Host list'))),
          ),
        ),
      );
      await tester.pumpAndSettle();
      unawaited(
        navigator.currentState!.push(
          MaterialPageRoute<void>(
            builder: (_) => RuntimeWorkspacesScreen(
              host: host,
              initialSection: MobileHostSection.workspaces,
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      Finder section(String name) => find.byKey(ValueKey('host-section-$name'));
      Future<void> select(String name) async {
        await tester.tap(section(name));
        await tester.pumpAndSettle();
      }

      Future<void> swipe(double delta, {bool verifyMotion = false}) async {
        await tester.timedDragFrom(
          const Offset(160, 420),
          Offset(delta, 0),
          const Duration(milliseconds: 500),
        );
        if (verifyMotion) {
          await tester.pump();
          final slide = find.byKey(const ValueKey('directional-tab-slide'));
          expect(
            tester.widget<FractionalTranslation>(slide).translation.dx * delta,
            lessThan(0),
          );
          await tester.pump(const Duration(milliseconds: 60));
          expect(
            tester.widget<FractionalTranslation>(slide).translation.dx.abs(),
            inExclusiveRange(0, .32),
          );
        }
        await tester.pumpAndSettle();
      }

      Finder query(String hint) => find.byWidgetPredicate(
        (widget) => widget is TextField && widget.decoration?.hintText == hint,
      );
      const agentSearch = 'Search agents, terminals, projects, workspaces';
      String text(Finder finder) =>
          tester.widget<TextField>(finder).controller!.text;
      final route = observer.topRoute;
      for (final name in ['chat', 'workspaces', 'agents', 'quotas']) {
        expect(section(name).hitTestable(), findsOneWidget);
      }
      expect(section('tabs'), findsNothing);
      expect(
        find.byType(MobileManagementPage, skipOffstage: false),
        findsNothing,
      );
      expect(
        client.calls.where((call) => call.startsWith('listTabs')),
        isEmpty,
      );
      expect(projects.loads, 0);
      expect(section('projects'), findsNothing);
      expect(quotas.loads, 0);
      await swipe(110);
      expect(find.byType(MobileManagementPage), findsOneWidget);
      await swipe(-110);
      expect(
        find.byType(MobileManagementPage),
        findsOneWidget,
        reason: 'a finger that moves sideways answers a message there',
      );
      await select('workspaces');
      await tester.enterText(query('Search workspaces'), 'Needle');
      FocusManager.instance.primaryFocus?.unfocus();
      await tester.pumpAndSettle();

      await swipe(-110, verifyMotion: true);
      expect(find.byType(MobileAgentDashboardScreen), findsOneWidget);
      await tester.enterText(query(agentSearch), 'Needle');
      FocusManager.instance.primaryFocus?.unfocus();
      await tester.pumpAndSettle();
      expect(
        client.calls.where((call) => call.startsWith('listTabs')).length,
        1,
      );
      final list = find.descendant(
        of: find.byType(MobileAgentDashboardScreen),
        matching: find.byType(CustomScrollView),
      );
      await tester.drag(list, const Offset(0, -450));
      await tester.pumpAndSettle();
      final scrollable = find.descendant(
        of: list,
        matching: find.byType(Scrollable),
      );
      final position = tester.state<ScrollableState>(scrollable).position;
      final pixels = position.pixels;
      expect(pixels, greaterThan(200));

      await swipe(-110);
      expect(find.byType(AgentQuotasScreen), findsOneWidget);
      expect(quotas.loads, 1);
      expect(
        projects.loads,
        0,
        reason: 'management is not a swipe destination',
      );
      await swipe(-110);
      expect(
        find.byType(AgentQuotasScreen),
        findsOneWidget,
        reason: 'no wrapping at end',
      );
      await swipe(110, verifyMotion: true);
      expect(find.byType(MobileAgentDashboardScreen), findsOneWidget);
      expect(text(query(agentSearch)), 'Needle');
      expect(
        tester.state<ScrollableState>(scrollable).position,
        same(position),
      );
      expect(position.pixels, closeTo(pixels, 1));
      expect(
        client.calls.where((call) => call.startsWith('listTabs')).length,
        1,
      );

      // A late verification must not open a terminal over a different section.
      final visibleTile = find.byType(MobileExistingTabRow).hitTestable().first;
      client.delayed = Completer<List<WorkspaceTabSummary>>();
      await tester.tap(visibleTile);
      await tester.pump();
      expect(
        client.calls.where((call) => call.startsWith('listTabs')).length,
        2,
      );
      await select('quotas');
      client.delayed!.complete(client.entries);
      await tester.pumpAndSettle();
      expect(find.byType(AgentQuotasScreen), findsOneWidget);
      expect(find.byType(WorkspaceTabsScreen), findsNothing);
      expect(client.attachments, isEmpty);

      await select('agents');
      expect(text(query(agentSearch)), 'Needle');
      expect(observer.topRoute, same(route));

      await select('workspaces');
      expect(text(query('Search workspaces')), 'Needle');
      expect(projects.loads, 0);
      expect(quotas.loads, 1);
      // Project management remains available, but is a separate route.
      await tester.tap(find.byTooltip('Host management'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Manage Projects'));
      await tester.pumpAndSettle();
      expect(find.byType(ProjectsScreen), findsOneWidget);
      expect(find.text('Example project'), findsOneWidget);
      expect(projects.loads, 1);
      expect(section('workspaces'), findsNothing);
      expect(observer.topRoute, isNot(same(route)));
      final projectList = find.descendant(
        of: find.byType(ProjectsScreen),
        matching: find.byType(CustomScrollView),
      );
      await tester.drag(projectList, const Offset(0, -420));
      await tester.pumpAndSettle();
      final projectScrollable = find.descendant(
        of: projectList,
        matching: find.byType(Scrollable),
      );
      expect(
        tester.state<ScrollableState>(projectScrollable).position.pixels,
        greaterThan(200),
      );
      // Edge back from management returns to Workspace, not Host list.
      await tester.timedDragFrom(
        const Offset(4, 380),
        const Offset(150, 0),
        const Duration(milliseconds: 500),
      );
      await tester.pumpAndSettle();
      expect(observer.topRoute, same(route));
      expect(text(query('Search workspaces')), 'Needle');
      expect(find.byType(ProjectsScreen), findsNothing);
      expect(section('workspaces').hitTestable(), findsOneWidget);
      await select('quotas');
      expect(quotas.loads, 1);
      await tester.timedDragFrom(
        const Offset(4, 380),
        const Offset(150, 0),
        const Duration(milliseconds: 500),
      );
      await tester.pumpAndSettle();
      expect(find.text('Host list'), findsOneWidget);
      expect(navigator.currentState!.canPop(), isFalse);
      expect(tester.takeException(), isNull);
    },
  );
}
