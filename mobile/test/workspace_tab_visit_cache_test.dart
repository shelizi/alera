import 'dart:async';

import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/terminal/application/tabs_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/application/workspace_tab_visit_cache.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_tab_view.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

class _DelayedListClient extends FakeTerminalClient {
  Completer<void>? listGate;

  @override
  Future<List<WorkspaceTabSummary>> listTabs(String workspaceId) async {
    final gate = listGate;
    if (gate != null) await gate.future;
    return super.listTabs(workspaceId);
  }
}

void main() {
  test('scoped tab events only refresh the affected workspace', () async {
    final client = FakeTerminalClient()
      ..tabs = [fakeTab(id: 'a', title: 'First')];
    final container = ProviderContainer(
      overrides: [
        terminalClientProvider('host').overrideWith((ref) async => client),
      ],
    );
    addTearDown(container.dispose);
    addTearDown(client.dispose);
    final provider = tabsControllerProvider('host', 'workspace-1');
    final listener = container.listen(provider, (_, _) {});
    addTearDown(listener.close);
    await container.read(provider.future);
    int calls() =>
        client.calls.where((call) => call == 'listTabs workspace-1').length;
    final initial = calls();
    expect(initial, 1);
    client.emitEvent('workspaceTabsChanged', payload: {'workspaceId': 'other'});
    await pumpEventQueue();
    await container.pump();
    expect(calls(), initial);
    client.emitEvent(
      'workspaceTabsChanged',
      payload: {'workspaceId': 'workspace-1'},
    );
    await pumpEventQueue();
    await container.pump();
    await container.read(provider.future);
    expect(calls(), initial + 1);
    client.emitEvent('workspaceTabsChanged');
    await pumpEventQueue();
    await container.pump();
    await container.read(provider.future);
    expect(calls(), initial + 2);
    client.emitEvent('workspaceTabsChanged', payload: {'workspaceId': ''});
    await pumpEventQueue();
    await container.pump();
    await container.read(provider.future);
    expect(calls(), initial + 3);
  });

  test('metadata cache bounds, source isolation and exact recent session', () {
    final cache = WorkspaceTabVisitCache();
    final source = Object();
    const scope = ('host-a', 'workspace-1');
    final tab = fakeTab(
      id: 'a',
      title: 'Original',
      runtimeTitle: 'Task',
      pinned: true,
    );
    cache.recordTabs(scope, source, [
      tab,
      fakeTab(id: 'foreign', title: 'Other', workspaceId: 'other'),
    ]);
    cache.rememberSelection(scope, tab);
    final cached = cache.cachedTabs(scope, source)!;
    expect(cached.single.displayTitle, 'Task');
    expect(cached.single.isPinned, isTrue);
    expect(
      cached.single.payload.keys,
      unorderedEquals(['terminalSessionId', 'pinned']),
    );
    expect(cache.cachedTabs(scope, Object()), isNull);
    expect(cache.cachedTabs(('host-b', 'workspace-1'), source), isNull);
    expect(cache.selectionFor(scope)?.sessionId, 'session-a');
    final replacement = WorkspaceTabSummary(
      id: 'a',
      workspaceId: 'workspace-1',
      kind: 'terminal',
      title: 'Replaced',
      payload: {'terminalSessionId': 'new-session'},
    );
    cache.recordTabs(scope, source, [replacement]);
    expect(cache.selectionFor(scope), isNull);
    cache.rememberSelection(scope, replacement);
    cache.forgetTab(scope, 'a');
    expect(cache.selectionFor(scope), isNull);
    expect(cache.cachedTabs(scope, source), isEmpty);
    for (var i = 0; i < WorkspaceTabVisitCache.maxWorkspaces; i++) {
      cache.recordTabs(('host-a', 'w$i'), source, []);
    }
    expect(cache.length, WorkspaceTabVisitCache.maxWorkspaces);
    expect(cache.cachedTabs(scope, source), isNull);
    final tooMany = [
      for (var i = 0; i <= WorkspaceTabVisitCache.maxTabsPerWorkspace; i++)
        fakeTab(id: 'id$i', title: 'Tab $i'),
    ];
    cache.recordTabs(scope, source, tooMany);
    expect(cache.cachedTabs(scope, source), isNull);
    cache.rememberSelection(scope, tooMany.last);
    expect(cache.selectionFor(scope)?.tabId, tooMany.last.id);
  });

  testWidgets(
    'returning workspace shows read-only tabs then restores the last verified selection',
    (tester) async {
      tester.view.physicalSize = const Size(480, 720);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final client = _DelayedListClient()
        ..tabs = [
          fakeTab(id: 'a', title: 'First'),
          fakeTab(id: 'b', title: 'Second'),
        ];
      addTearDown(client.dispose);
      final navigatorKey = GlobalKey<NavigatorState>();
      final container = ProviderContainer(
        overrides: [
          terminalClientProvider('host').overrideWith((ref) async => client),
          workspaceClientProvider('host').overrideWith((ref) async => client),
        ],
      );
      addTearDown(container.dispose);
      final keepConnection = container.listen(
        terminalClientProvider('host'),
        (_, _) {},
      );
      addTearDown(keepConnection.close);
      await tester.pumpWidget(
        UncontrolledProviderScope(
          container: container,
          child: MaterialApp(
            navigatorKey: navigatorKey,
            home: const Scaffold(body: Text('Workspace list')),
          ),
        ),
      );
      await tester.pumpAndSettle();

      Future<void> open({
        String? initialTabId,
        String? sessionId,
        bool fallback = true,
        bool settle = true,
      }) async {
        unawaited(
          navigatorKey.currentState!.push<void>(
            MaterialPageRoute(
              builder: (_) => WorkspaceTabsScreen(
                hostId: 'host',
                initialTabId: initialTabId,
                initialTerminalSessionId: sessionId,
                selectFallbackTab: fallback,
                workspace: const WorkspaceSummary(
                  id: 'workspace-1',
                  projectId: 'project',
                  name: 'Workspace',
                  path: '/repo',
                ),
              ),
            ),
          ),
        );
        if (settle) {
          await tester.pumpAndSettle();
        } else {
          await tester.pump();
          await tester.pump(const Duration(milliseconds: 400));
        }
      }

      Future<void> leave() async {
        navigatorKey.currentState!.pop();
        await tester.pumpAndSettle();
        await tester.pump();
      }

      String selected() =>
          tester.widget<TerminalTabView>(find.byType(TerminalTabView)).tabId;

      await open();
      expect(selected(), 'a');
      await tester.tap(find.text('Second').hitTestable());
      await tester.pumpAndSettle();
      expect(selected(), 'b');
      await leave();
      expect(
        container.exists(tabsControllerProvider('host', 'workspace-1')),
        isFalse,
      );

      final before = client.attachments.length;
      client.listGate = Completer<void>();
      await open(settle: false);
      expect(
        find.byKey(const ValueKey('workspace-tabs-verifying')),
        findsOneWidget,
      );
      expect(find.text('First'), findsOneWidget);
      expect(find.text('Second'), findsOneWidget);
      expect(find.byType(TerminalTabView), findsNothing);
      expect(client.attachments.length, before);
      for (final chip in tester.widgetList<InputChip>(find.byType(InputChip))) {
        expect(chip.onSelected, isNull);
        expect(chip.onDeleted, isNull);
      }
      expect(
        tester
            .widget<IconButton>(
              find.byWidgetPredicate(
                (widget) => widget is IconButton && widget.tooltip == 'New Tab',
              ),
            )
            .onPressed,
        isNull,
      );
      client.listGate!.complete();
      client.listGate = null;
      await tester.pumpAndSettle();
      expect(selected(), 'b');
      expect(client.attachments.length, before + 1);
      await leave();

      // An explicit notification/deep-link target beats the remembered tab.
      await open(initialTabId: 'a', sessionId: 'session-a', fallback: false);
      expect(selected(), 'a');
      await tester.tap(find.text('Second').hitTestable());
      await tester.pumpAndSettle();
      await leave();

      // Desktop closes the remembered tab while this route is absent.
      final beforeRemoval = client.attachments.length;
      client.listGate = Completer<void>();
      await open(settle: false);
      expect(find.text('Second'), findsOneWidget);
      expect(client.attachments.length, beforeRemoval);
      client.tabs = [fakeTab(id: 'a', title: 'First')];
      client.listGate!.complete();
      client.listGate = null;
      await tester.pumpAndSettle();
      expect(find.text('Second'), findsNothing);
      expect(selected(), 'a');
      expect(client.attachments.length, beforeRemoval + 1);
      expect(client.attachments.last.tabId, 'a');
      await leave();

      final beforeMissing = client.attachments.length;
      await open(initialTabId: 'b', sessionId: 'session-b', fallback: false);
      expect(find.byType(TerminalTabView), findsNothing);
      expect(client.attachments.length, beforeMissing);
      expect(tester.takeException(), isNull);
      await leave();
    },
  );
}
