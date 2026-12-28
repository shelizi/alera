import 'dart:async';

import 'package:alera_mobile/src/features/accounts/application/cloud_account_providers.dart';
import 'package:alera_mobile/src/features/hosts/application/host_providers.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/projects/application/projects_controller.dart';
import 'package:alera_mobile/src/features/projects/domain/project_management_models.dart';
import 'package:alera_mobile/src/features/projects/presentation/projects_screen.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_list_refresh_gate.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_list_visit_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_view_prefs.dart';
import 'package:alera_mobile/src/features/workbench/presentation/runtime_workspaces_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';
import 'support/memory_cloud_account_repository.dart';
import 'support/memory_host_repository.dart';

class _ListClient extends FakeTerminalClient implements MobileRuntimeClient {
  int sidebarReads = 0;
  int projectReads = 0;
  int cloneReads = 0;
  Completer<void>? sidebarGate;
  Completer<void>? projectGate;
  List<ProjectSummary> projectRows = [
    for (var i = 0; i < 80; i++)
      ProjectSummary(
        id: 'project-$i',
        name: 'Project ${i.toString().padLeft(3, '0')}',
        repoPath: '/repo/$i',
      ),
  ];
  List<WorkspaceSummary> workspaceRows = [
    for (var i = 0; i < 80; i++)
      WorkspaceSummary(
        id: 'workspace-$i',
        projectId: 'project-0',
        name: 'Workspace ${i.toString().padLeft(3, '0')}',
        path: '/workspace/$i',
      ),
  ];

  @override
  bool get isConnectionUsable => true;

  @override
  Set<String> get runtimeCapabilities => const <String>{};
  @override
  bool get supportsProjectManagement => true;
  @override
  bool get supportsWorkspaceSections => false;
  @override
  bool get supportsWorkspaceArchive => false;
  @override
  bool get supportsBranchRemoval => false;
  @override
  bool get supportsWorkspaceBranchSwitch => false;
  @override
  Future<List<ProjectSummary>> listProjects() async {
    projectReads++;
    await projectGate?.future;
    return projectRows;
  }

  @override
  Future<List<ProjectCloneJob>> listProjectCloneJobs() async {
    cloneReads++;
    return [];
  }

  @override
  Future<WorkspaceSidebarSnapshot> workspaceSidebarSnapshot() async {
    sidebarReads++;
    await sidebarGate?.future;
    return WorkspaceSidebarSnapshot(
      projects: projectRows,
      workspaces: workspaceRows,
      tags: [],
      activity: {},
      viewPrefs: const MobileViewPrefs(groupBy: MobileWorkspaceGroupBy.none),
      confirmWorkspaceRemoval: true,
    );
  }

  @override
  Future<MobileViewPrefs> loadWorkbenchViewPrefs() async =>
      const MobileViewPrefs(groupBy: MobileWorkspaceGroupBy.none);

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _Connection extends HostConnectionController {
  _Connection(this.client);
  final MobileRuntimeClient client;
  @override
  Future<MobileRuntimeClient> build(String hostId) async => client;
}

void main() {
  test('cache is bounded and labels and offsets are scoped to the authenticated source', () {
    final cache = MobileListVisitCache();
    final source = Object();
    const scope = ('host', MobileListKind.workspaces);
    cache.record(scope, source, 'layout-a', [
      const MobileListLabel(title: 'First'),
      MobileListLabel(title: 'x' * 500, depth: 90),
    ]);
    cache.saveOffset(scope, source, 'layout-a', 880);
    expect(cache.offsetFor(scope, source, 'layout-a'), 880);
    expect(cache.offsetFor(scope, source, 'layout-b'), 0);
    expect(cache.visit(scope, Object()), isNull);
    expect(cache.visit(('host', MobileListKind.projects), source), isNull);
    expect(
      cache.visit(scope, source)!.labels!.last.title.length,
      lessThanOrEqualTo(MobileListVisitCache.maxTitleCodeUnits),
    );
    expect(cache.visit(scope, source)!.labels!.last.depth, 4);
    cache.record(
      scope,
      source,
      'layout-a',
      List.filled(
        MobileListVisitCache.maxLabels + 1,
        const MobileListLabel(title: 'Too many'),
      ),
    );
    expect(cache.visit(scope, source)!.labels, isNull);
    expect(cache.offsetFor(scope, source, 'layout-a'), 880);
    for (var i = 0; i < MobileListVisitCache.maxEntries; i++) {
      cache.record(('host-$i', MobileListKind.workspaces), source, 'a', []);
    }
    expect(cache.length, MobileListVisitCache.maxEntries);
    expect(cache.visit(scope, source), isNull);
  });

  testWidgets(
    'fixed-window gate merges bursts and retains one follow-up during in-flight read',
    (tester) async {
      var refreshes = 0;
      final gate = MobileListRefreshGate(() => refreshes++);
      gate.settled();
      for (var i = 0; i < 100; i++) {
        gate.changed(coalesce: true);
      }
      await tester.pump(const Duration(milliseconds: 119));
      expect(refreshes, 0);
      await tester.pump(const Duration(milliseconds: 1));
      expect(refreshes, 1);
      for (var i = 0; i < 50; i++) {
        gate.changed(coalesce: true);
      }
      await tester.pump(const Duration(seconds: 1));
      expect(refreshes, 1);
      gate.settled();
      await tester.pump(MobileListRefreshGate.interval);
      expect(refreshes, 2);
      gate.settled();
      gate.changed(coalesce: false);
      expect(refreshes, 3);
      gate.settled();
      gate.changed(coalesce: true);
      gate.dispose();
      await tester.pump(const Duration(seconds: 1));
      expect(refreshes, 3);
    },
  );

  testWidgets(
    'real workspace and project screens retain scroll and verify cached labels',
    (tester) async {
      tester.view.physicalSize = const Size(480, 720);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final host = PairedHostProfile(
        id: 'host',
        displayName: 'Host',
        endpoint: 'ws://127.0.0.1:6768',
        runtimeId: 'host',
        deviceId: 'phone',
        pairedAt: DateTime.utc(2026),
      );
      final repository = MemoryHostRepository();
      await repository.savePairedHost(host, 'test-token');
      final client = _ListClient();
      addTearDown(client.dispose);
      final container = ProviderContainer(
        overrides: [
          hostRepositoryProvider.overrideWithValue(repository),
          cloudAccountRepositoryProvider.overrideWithValue(
            MemoryCloudAccountRepository(),
          ),
          hostConnectionControllerProvider.overrideWith2(
            (_) => _Connection(client),
          ),
          workspaceClientProvider(host.id).overrideWith((ref) async => client),
        ],
      );
      addTearDown(container.dispose);
      final connection = container.listen(
        hostConnectionControllerProvider(host.id),
        (_, _) {},
      );
      final workbench = container.listen(
        workspaceClientProvider(host.id),
        (_, _) {},
      );
      addTearDown(connection.close);
      addTearDown(workbench.close);
      final nav = GlobalKey<NavigatorState>();
      await tester.pumpWidget(
        UncontrolledProviderScope(
          container: container,
          child: MaterialApp(
            navigatorKey: nav,
            home: const Scaffold(body: Text('Host list')),
          ),
        ),
      );
      await tester.pumpAndSettle();

      Future<void> open(Widget screen, {bool wait = true}) async {
        unawaited(
          nav.currentState!.push<void>(
            MaterialPageRoute(builder: (_) => screen),
          ),
        );
        if (wait) {
          await tester.pumpAndSettle();
        } else {
          await tester.pump();
          await tester.pump(const Duration(milliseconds: 350));
        }
      }

      Future<void> leave() async {
        nav.currentState!.pop();
        await tester.pumpAndSettle();
        await tester.pump();
      }

      ScrollController scroll() => tester
          .widget<CustomScrollView>(find.byType(CustomScrollView))
          .controller!;
      final verifying = find.byKey(
        const ValueKey('mobile-list-cache-verifying'),
      );

      await open(
        RuntimeWorkspacesScreen(host: host, initialSection: .workspaces),
      );
      final original = scroll();
      original.jumpTo(900);
      await tester.pumpAndSettle();
      final workspaceOffset = original.offset;
      expect(workspaceOffset, greaterThan(500));

      // Burst while the visible list is mounted, then more events while
      // the first new snapshot is delayed. No extra in-flight requests.
      final baseline = client.sidebarReads;
      client.sidebarGate = Completer<void>();
      for (var i = 0; i < 100; i++) {
        client.emitEvent('agentPresenceChanged');
      }
      await tester.pump();
      await tester.pump(MobileListRefreshGate.interval);
      await tester.pump();
      expect(client.sidebarReads, baseline + 1);
      expect(scroll(), same(original));
      for (var i = 0; i < 50; i++) {
        client.emitEvent('workspaceActivityChanged');
      }
      await tester.pump(const Duration(milliseconds: 400));
      expect(client.sidebarReads, baseline + 1);
      client.sidebarGate!.complete();
      client.sidebarGate = null;
      await tester.pump();
      await tester.pump(MobileListRefreshGate.interval);
      await tester.pumpAndSettle();
      expect(client.sidebarReads, baseline + 2);
      expect(scroll(), same(original));
      expect(scroll().offset, closeTo(workspaceOffset, 1));
      await leave();
      expect(
        container.exists(workspaceListControllerProvider(host.id)),
        isFalse,
      );

      client.sidebarGate = Completer<void>();
      await open(
        RuntimeWorkspacesScreen(host: host, initialSection: .workspaces),
        wait: false,
      );
      expect(verifying, findsOneWidget);
      expect(find.text('Workspace 000'), findsOneWidget);
      expect(find.byTooltip('New Workspace'), findsNothing);
      client.sidebarGate!.complete();
      client.sidebarGate = null;
      await tester.pumpAndSettle();
      expect(verifying, findsNothing);
      expect(scroll().offset, closeTo(workspaceOffset, 1));
      await leave();

      await open(ProjectsScreen(host: host));
      final projectScroll = scroll();
      projectScroll.jumpTo(1200);
      await tester.pumpAndSettle();
      final projectOffset = projectScroll.offset;
      expect(projectOffset, greaterThan(500));
      await leave();
      expect(container.exists(projectsControllerProvider(host.id)), isFalse);

      client.projectGate = Completer<void>();
      await open(ProjectsScreen(host: host), wait: false);
      expect(verifying, findsOneWidget);
      expect(find.text('Project 000'), findsOneWidget);
      expect(find.text('Add Project'), findsNothing);
      expect(find.byType(PopupMenuButton), findsNothing);
      client.projectGate!.complete();
      client.projectGate = null;
      await tester.pumpAndSettle();
      expect(scroll().offset, closeTo(projectOffset, 1));
      expect(find.text('Add Project'), findsOneWidget);

      // Repeat structural invalidation: subscriptions must not be lost.
      final reads = client.projectReads;
      client.emitEvent('projectsChanged');
      await tester.pumpAndSettle();
      expect(client.projectReads, reads + 1);
      client.emitEvent('projectsChanged');
      await tester.pumpAndSettle();
      expect(client.projectReads, reads + 2);
      expect(scroll().offset, closeTo(projectOffset, 1));
      await leave();
      expect(tester.takeException(), isNull);
    },
  );
}
