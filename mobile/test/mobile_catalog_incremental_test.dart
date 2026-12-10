import 'dart:async';

import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_existing_tabs_provider.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_search_index.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_view_prefs.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_dashboard_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_existing_tabs_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

class _CatalogClient extends FakeTerminalClient {
  final ids = List.generate(24, (i) => 'workspace-$i');
  final Map<String, int> counts = {};
  final Map<String, Completer<void>> gates = {};
  Completer<void>? sidebarGate;
  List<AgentPresenceSummary> presence = [];
  int sidebarReads = 0;

  @override
  Future<WorkspaceSidebarSnapshot> workspaceSidebarSnapshot() async {
    sidebarReads++;
    await sidebarGate?.future;
    return WorkspaceSidebarSnapshot(
      projects: const [
        ProjectSummary(id: 'p', name: 'Project', repoPath: '/repo'),
      ],
      workspaces: [
        for (final id in ids)
          WorkspaceSummary(id: id, projectId: 'p', name: id, path: '/repo/$id'),
      ],
      tags: const [],
      activity: const {},
      viewPrefs: const MobileViewPrefs(),
      confirmWorkspaceRemoval: true,
      agentPresence: presence,
      terminalTabCountByWorkspaceId: Map.of(counts),
    );
  }

  @override
  Future<List<WorkspaceTabSummary>> listTabs(String workspaceId) async {
    calls.add('listTabs $workspaceId');
    await gates[workspaceId]?.future;
    return tabs.where((tab) => tab.workspaceId == workspaceId).toList();
  }

  List<String> get tabReads =>
      calls.where((call) => call.startsWith('listTabs ')).toList();
}

void main() {
  test(
    'search normalizes once, narrows candidates and handles broadening exactly',
    () {
      final documents = [
        for (var i = 0; i < 1000; i++)
          i < 20 ? 'Codex project needle $i' : 'Claude routine $i',
      ];
      var built = 0;
      final index = MobileSearchIndex(documents, (String text) {
        built++;
        return text;
      });
      List<String> expected(String query) => documents
          .where(
            (doc) =>
                MobileSearchIndex.terms(query)
                    .every(doc.toLowerCase().contains),
          )
          .toList();

      expect(index.search('NEEDLE'), expected('needle'));
      expect(built, 1000);
      expect(index.lastCandidateCount, 1000);
      expect(index.search('needle 1'), expected('needle 1'));
      expect(index.lastCandidateCount, 20);
      expect(built, 1000);
      final result = index.search(' needle 1 ');
      expect(index.lastCandidateCount, 0);
      expect(index.search('needle 1'), same(result));
      expect(index.search('Claude'), expected('Claude'));
      expect(index.lastCandidateCount, 1000);
      expect(built, 1000);
      expect(index.search(''), documents);
      final oversized =
          'x' * (MobileSearchIndex.maxDocumentCodeUnits + 1) + '尾端';
      final huge = MobileSearchIndex([oversized], (String text) => text);
      expect(huge.search('尾端'), [oversized]);
      expect(huge.cachedDocumentCount, 0);
      expect(huge.cachedCodeUnits, 0);
    },
  );

  test('mounted catalog only rereads dirty workspaces and keeps global identity checks', () async {
    final client = _CatalogClient();
    client.tabs = [
      for (final id in client.ids)
        fakeTab(id: 'tab-$id', title: 'Original $id', workspaceId: id),
    ];
    client.counts.addEntries(client.ids.map((id) => MapEntry(id, 1)));
    final container = ProviderContainer(
      overrides: [
        workspaceClientProvider('host').overrideWith((ref) async => client),
        terminalClientProvider('host').overrideWith((ref) async => client),
      ],
    );
    addTearDown(client.dispose);
    addTearDown(container.dispose);
    final provider = mobileExistingTabsProvider('host');
    final sub = container.listen(provider, (_, _) {});
    addTearDown(sub.close);
    final initial = await container.read(provider.future);
    expect(initial.entries.length, 24);
    expect(client.tabReads.length, 24);

    client.calls.clear();
    final notifier = container.read(provider.notifier);
    await notifier.refreshChanges();
    expect(client.tabReads, isEmpty);
    expect(client.sidebarReads, 1);

    client.tabs[0] = fakeTab(
      id: 'tab-workspace-0',
      title: 'Renamed',
      workspaceId: 'workspace-0',
    );
    for (var i = 0; i < 100; i++) {
      client.emitEvent(
        'workspaceTabsChanged',
        payload: {'workspaceId': 'workspace-0'},
      );
    }
    await pumpEventQueue();
    expect(
      client.tabReads,
      isEmpty,
      reason: 'events do not start background scans',
    );
    await notifier.refreshChanges();
    expect(client.tabReads, ['listTabs workspace-0']);
    expect(
      container
          .read(provider)
          .requireValue
          .entries
          .any((entry) => entry.tab.displayTitle == 'Renamed'),
      isTrue,
    );

    // A scoped event plus count drift on a second workspace refreshes both.
    client.calls.clear();
    client.tabs.add(
      fakeTab(id: 'new-tab', title: 'New', workspaceId: 'workspace-1'),
    );
    client.counts['workspace-1'] = 2;
    client.emitEvent(
      'workspaceTabsChanged',
      payload: {'workspaceId': 'workspace-0'},
    );
    await pumpEventQueue();
    await notifier.refreshChanges();
    expect(
      client.tabReads,
      unorderedEquals(['listTabs workspace-0', 'listTabs workspace-1']),
    );
    expect(container.read(provider).requireValue.entries.length, 25);

    // Metadata changes update agent state without rescanning unchanged tabs.
    client.calls.clear();
    client.presence = const [
      AgentPresenceSummary(
        terminalSessionId: 'session-new-tab',
        workspaceId: 'workspace-1',
        tabId: 'new-tab',
        agentType: 'codex',
        state: 'waiting',
      ),
    ];
    client.emitEvent('agentPresenceChanged');
    await pumpEventQueue();
    await notifier.refreshChanges();
    expect(client.tabReads, isEmpty);
    expect(
      container
          .read(provider)
          .requireValue
          .entries
          .singleWhere((entry) => entry.tab.id == 'new-tab')
          .agent
          ?.state,
      'waiting',
    );

    // A duplicated owner conflicts with an unchanged retained list too.
    client.tabs.add(
      fakeTab(id: 'new-tab', title: 'Duplicate', workspaceId: 'workspace-2'),
    );
    client.counts['workspace-2'] = 2;
    client.emitEvent(
      'workspaceTabsChanged',
      payload: {'workspaceId': 'workspace-2'},
    );
    await pumpEventQueue();
    await notifier.refreshChanges();
    expect(client.tabReads, ['listTabs workspace-2']);
    expect(
      container
          .read(provider)
          .requireValue
          .entries
          .where((entry) => entry.tab.id == 'new-tab'),
      isEmpty,
    );

    client.calls.clear();
    client.emitEvent('workspaceTabsChanged');
    await pumpEventQueue();
    await notifier.refreshChanges();
    expect(client.tabReads.length, 24);
    client.calls.clear();
    container.invalidate(provider);
    await container.read(provider.future);
    expect(
      client.tabReads.length,
      24,
      reason: 'manual refresh never trusts retained lists',
    );
    expect(client.attachments, isEmpty);
  });

  test(
    'changes during incremental read are not lost; concurrent returns share it',
    () async {
      final client = _CatalogClient();
      client.tabs = [
        for (final id in client.ids)
          fakeTab(id: id, title: id, workspaceId: id),
      ];
      final container = ProviderContainer(
        overrides: [
          workspaceClientProvider('host').overrideWith((ref) async => client),
          terminalClientProvider('host').overrideWith((ref) async => client),
        ],
      );
      addTearDown(client.dispose);
      addTearDown(container.dispose);
      final provider = mobileExistingTabsProvider('host');
      final sub = container.listen(provider, (_, _) {});
      addTearDown(sub.close);
      await container.read(provider.future);
      final notifier = container.read(provider.notifier);
      client.calls.clear();
      final gate = Completer<void>();
      client.gates['workspace-0'] = gate;
      final first = notifier.refreshChanges(visitedWorkspaceId: 'workspace-0');
      await pumpEventQueue();
      expect(client.tabReads, ['listTabs workspace-0']);
      expect(container.read(provider).requireValue.refreshing, isTrue);
      client.emitEvent(
        'terminalTitleChanged',
        payload: {'workspaceId': 'workspace-1'},
      );
      await pumpEventQueue();
      final second = notifier.refreshChanges();
      await pumpEventQueue();
      expect(client.tabReads, ['listTabs workspace-0']);
      gate.complete();
      await Future.wait([first, second]);
      expect(container.read(provider).requireValue.refreshing, isFalse);
      await notifier.refreshChanges();
      expect(client.tabReads, ['listTabs workspace-0', 'listTabs workspace-1']);
      expect(client.attachments, isEmpty);
    },
  );
  testWidgets(
    'cold return previews are read-only and verified lists restore scroll',
    (tester) async {
      tester.view.physicalSize = const Size(480, 720);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final client = _CatalogClient();
      client.tabs = [
        for (final id in client.ids)
          fakeTab(id: 'tab-$id', title: 'Terminal $id', workspaceId: id),
      ];
      client.presence = [
        for (final id in client.ids)
          AgentPresenceSummary(
            terminalSessionId: 'session-tab-$id',
            workspaceId: id,
            tabId: 'tab-$id',
            agentType: 'codex',
            state: 'done',
            prompt: 'Private running prompt $id',
          ),
      ];
      final container = ProviderContainer(
        overrides: [
          workspaceClientProvider('host').overrideWith((ref) async => client),
          terminalClientProvider('host').overrideWith((ref) async => client),
        ],
      );
      addTearDown(client.dispose);
      addTearDown(container.dispose);
      final workspace = container.listen(
        workspaceClientProvider('host'),
        (_, _) {},
      );
      final terminal = container.listen(
        terminalClientProvider('host'),
        (_, _) {},
      );
      addTearDown(workspace.close);
      addTearDown(terminal.close);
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

      ScrollController scroll() =>
          tester.widget<ListView>(find.byType(ListView)).controller!;
      final verifying = find.byKey(
        const ValueKey('mobile-list-cache-verifying'),
      );

      const agents = MobileAgentDashboardScreen(hostId: 'host');
      await open(agents);
      scroll().jumpTo(700);
      await tester.pumpAndSettle();
      final agentOffset = scroll().offset;
      expect(agentOffset, greaterThan(500));
      await leave();

      client.sidebarGate = Completer<void>();
      await open(agents, wait: false);
      expect(verifying, findsOneWidget);
      expect(find.textContaining('Private running prompt'), findsNothing);
      expect(find.byTooltip('Agent actions'), findsNothing);
      expect(
        tester.widget<IconButton>(
          find.byWidgetPredicate(
            (widget) => widget is IconButton && widget.tooltip == 'New Agent',
          ),
        ).onPressed,
        isNull,
      );
      client.sidebarGate!.complete();
      client.sidebarGate = null;
      await tester.pumpAndSettle();
      expect(scroll().offset, closeTo(agentOffset, 1));
      await leave();

      const tabs = MobileExistingTabsScreen(hostId: 'host');
      await open(tabs);
      scroll().jumpTo(600);
      await tester.pumpAndSettle();
      final tabOffset = scroll().offset;
      expect(tabOffset, greaterThan(500));
      await leave();
      client.sidebarGate = Completer<void>();
      await open(tabs, wait: false);
      expect(verifying, findsOneWidget);
      expect(
        tester
            .widgetList<ListTile>(find.byType(ListTile))
            .every((tile) => tile.onTap == null),
        isTrue,
      );
      expect(client.attachments, isEmpty);
      client.sidebarGate!.complete();
      client.sidebarGate = null;
      await tester.pumpAndSettle();
      expect(scroll().offset, closeTo(tabOffset, 1));
      expect(client.attachments, isEmpty);
      await leave();
      expect(tester.takeException(), isNull);
    },
  );
}
