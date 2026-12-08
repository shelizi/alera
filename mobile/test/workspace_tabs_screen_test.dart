import 'dart:async';

import 'package:alera_mobile/src/app/app_navigation.dart';
import 'package:alera_mobile/src/app/edge_back_navigation.dart';

import 'package:alera_mobile/src/app/theme/alera_theme.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_rename_dialog.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_history_screen.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_session_controller.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_keys_settings_screen.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_tab_view.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_picker_sheet.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:xterm2/xterm.dart';

import 'support/fake_terminal_client.dart';

class _PinClient extends FakeTerminalClient
    implements MobileObservedTabPinClient {
  @override
  bool supportsTabPin = true;

  @override
  Future<void> setObservedTabPinned(
    WorkspaceTabSummary tab,
    bool pinned,
  ) async {
    calls.add('pin ${tab.id} $pinned ${tab.updatedAtRevision}');
    final old = tabs.singleWhere((item) => item.id == tab.id);
    expect(old.updatedAtRevision, tab.updatedAtRevision);
    final payload = {...old.payload};
    if (pinned) {
      payload['pinned'] = true;
    } else {
      payload.remove('pinned');
    }
    final updated = WorkspaceTabSummary(
      id: old.id,
      workspaceId: old.workspaceId,
      kind: old.kind,
      title: old.title,
      payload: payload,
      runtimeTitle: old.runtimeTitle,
      updatedAtRevision: '2026-12-04T01:02:04.000Z',
    );
    // Emulate a host listing that moves the updated Tab to the front.
    tabs = [updated, ...tabs.where((item) => item.id != tab.id)];
  }
}

class _GraphTabClient extends FakeTerminalClient {
  @override
  bool get supportsWorkspaceGitHistory => true;
}

class _GraphRuntime implements MobileRuntimeClient {
  final requests = <(String, MobileGitBranchScope, String?, int)>[];
  @override
  bool get supportsWorkspaceGitHistory => true;
  @override
  bool get supportsWorkspaceGitHistoryPaging => true;
  @override
  bool get supportsWorkspaceGitIntegrate => false;
  @override
  bool get supportsWorkspaceGitBranchHistory => true;
  @override
  bool get supportsWorkspaceGitCompare => false;

  @override
  Future<MobileWorkspaceGitHistory> loadWorkspaceGitHistoryPage(
    String workspaceId, {
    required MobileGitBranchScope scope,
    MobileGitSelectedBranch? selectedBranch,
    MobileGitHistoryCursor? cursor,
    int limit = 60,
  }) async {
    requests.add((workspaceId, scope, selectedBranch?.name, limit));
    return MobileWorkspaceGitHistory(
      branch: 'main',
      branchScope: scope.wireName,
      selectedBranch: selectedBranch,
      paged: true,
      refs: const [
        MobileWorkspaceGitRef(
          name: 'feature/topic',
          commitId: 'abc',
          remote: false,
        ),
      ],
      commits: const [
        MobileWorkspaceGitCommit(
          id: 'abc',
          summary: 'A real commit',
          message: 'A real commit',
          author: 'Author',
          timestamp: 10,
          parents: [],
        ),
      ],
    );
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _GraphConnection extends HostConnectionController {
  _GraphConnection(this.client);
  final MobileRuntimeClient client;
  @override
  Future<MobileRuntimeClient> build(String hostId) async => client;
}

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  testWidgets(
    'workspace owns right edge and retains panel pages and terminal',
    (tester) async {
      tester.view.physicalSize = const Size(360, 720);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final client = FakeTerminalClient()
        ..tabs = [
          fakeTab(id: 'a', title: 'Alpha'),
          fakeTab(id: 'b', title: 'Beta'),
        ];
      addTearDown(client.dispose);
      final navigator = GlobalKey<NavigatorState>();
      final observer = AleraRouteObserver();
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            terminalClientProvider('host-1')
                .overrideWith((ref) async => client),
            workspaceClientProvider('host-1')
                .overrideWith((ref) async => client),
          ],
          child: MaterialApp(
            navigatorKey: navigator,
            navigatorObservers: [observer],
            theme: buildAleraMobileDarkTheme().copyWith(
              platform: TargetPlatform.android,
            ),
            builder: (context, child) => AleraEdgeBackNavigation(
              navigatorKey: navigator,
              routeObserver: observer,
              child: child!,
            ),
            home: const Scaffold(body: Center(child: Text('Workspace list'))),
          ),
        ),
      );
      navigator.currentState!.push(
        MaterialPageRoute<void>(
          builder: (_) => const WorkspaceTabsScreen(
            hostId: 'host-1',
            initialTabId: 'a',
            workspace: WorkspaceSummary(
              id: 'workspace-1',
              projectId: 'project-1',
              name: 'Workspace',
              path: '/repo',
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final original = tester
          .widget<TerminalView>(find.byType(TerminalView))
          .terminal;
      final count = client.attachments.length;
      final panel = find.byKey(const ValueKey('workspace-side-panel'));
      final pages = find.byKey(const ValueKey('workspace-panel-pages'));
      NavigationBar navigation() => tester.widget<NavigationBar>(
        find.byKey(const ValueKey('workspace-panel-navigation')),
      );
      Future<void> edge({required bool right}) async {
        await tester.timedDragFrom(
          Offset(right ? 356 : 4, 310),
          Offset(right ? -170 : 170, 0),
          const Duration(milliseconds: 400),
        );
        await tester.pumpAndSettle();
      }

      await edge(right: true);
      expect(panel, findsOneWidget);
      expect(navigation().selectedIndex, 0);
      expect(find.text('Workspace list'), findsNothing);
      await tester.drag(pages, const Offset(-240, 0));
      await tester.pumpAndSettle();
      expect(navigation().selectedIndex, 1);
      await tester.tap(find.byKey(const ValueKey('workspace-panel-tabs')));
      await tester.pumpAndSettle();
      expect(navigation().selectedIndex, 3);
      final filter = find.widgetWithText(TextField, 'Find a tab');
      await tester.enterText(filter, 'Beta');
      await tester.pumpAndSettle();
      expect(find.text('1 of 2 tabs'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('workspace-panel-git')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('workspace-panel-tabs')));
      await tester.pumpAndSettle();
      expect(find.text('1 of 2 tabs'), findsOneWidget);
      await edge(right: false);
      expect(panel, findsNothing);
      expect(
        tester.widget<TerminalView>(find.byType(TerminalView)).terminal,
        same(original),
      );
      expect(client.attachments, hasLength(count));
      await edge(right: true);
      expect(navigation().selectedIndex, 3);
      expect(find.text('1 of 2 tabs'), findsOneWidget);
      await tester.tap(find.byTooltip('Close workspace panel'));
      await tester.pumpAndSettle();
      expect(client.attachments, hasLength(count));
      await edge(right: false);
      expect(find.text('Workspace list'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('active tab has an explicit outline, fill and title emphasis', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(320, 720);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final client = FakeTerminalClient()
      ..tabs = [
        fakeTab(id: 'a', title: 'Agent'),
        fakeTab(id: 'b', title: 'Terminal'),
      ];
    addTearDown(client.dispose);
    final theme = buildAleraMobileDarkTheme();
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          terminalClientProvider('host-1').overrideWith((ref) async => client),
          workspaceClientProvider('host-1').overrideWith((ref) async => client),
        ],
        child: MaterialApp(
          theme: theme,
          home: const WorkspaceTabsScreen(
            hostId: 'host-1',
            initialTabId: 'b',
            workspace: WorkspaceSummary(
              id: 'workspace-1',
              projectId: 'project-1',
              name: 'Workspace',
              path: '/repo',
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    InputChip chip(String id) => tester.widget<InputChip>(
      find.byKey(ValueKey('workspace-tab-chip-$id')),
    );
    void expectSelection(String activeId, String inactiveId) {
      final active = chip(activeId);
      final inactive = chip(inactiveId);
      final colors = theme.colorScheme;
      expect(active.selected, isTrue);
      expect(inactive.selected, isFalse);
      expect(active.side?.color, colors.primary);
      expect(inactive.side?.color, colors.outlineVariant);
      expect(active.side?.width, AleraTokens.strokeSm);
      expect(
        active.color?.resolve({WidgetState.selected}),
        isNot(inactive.color?.resolve({})),
      );
      expect(
        active.color?.resolve({WidgetState.selected, WidgetState.disabled}),
        active.color?.resolve({WidgetState.selected}),
      );
      expect(active.labelStyle?.fontWeight, FontWeight.w600);
      expect(inactive.labelStyle?.fontWeight, FontWeight.w400);
      expect(active.labelStyle?.color, colors.onSurface);
      expect(inactive.labelStyle?.color, colors.onSurfaceVariant);
      expect(active.onDeleted, isNotNull);
      expect(inactive.onDeleted, isNull);
    }

    expectSelection('b', 'a');
    await tester.tap(find.text('Agent').hitTestable());
    await tester.pumpAndSettle();
    expectSelection('a', 'b');
    expect(
      tester.widget<TerminalTabView>(find.byType(TerminalTabView)).tabId,
      'a',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'horizontal swipe follows pinned order, skips unsupported tabs and preserves drafts',
    (tester) async {
      tester.view.physicalSize = const Size(360, 720);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final client = FakeTerminalClient()
        ..tabs = [
          fakeTab(id: 'tab-2', title: 'Second terminal'),
          fakeTab(id: 'graph', title: 'Commit Graph', kind: 'gitHistory'),
          fakeTab(id: 'tab-1', title: 'First terminal', pinned: true),
          fakeTab(id: 'tab-3', title: 'Third terminal'),
        ];
      addTearDown(client.dispose);
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            terminalClientProvider('host-1')
                .overrideWith((ref) async => client),
            workspaceClientProvider('host-1')
                .overrideWith((ref) async => client),
          ],
          child: const MaterialApp(
            home: WorkspaceTabsScreen(
              hostId: 'host-1',
              initialTabId: 'tab-1',
              workspace: WorkspaceSummary(
                id: 'workspace-1',
                projectId: 'project-1',
                name: 'Workspace',
                path: '/repo',
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      String selected() =>
          tester.widget<TerminalTabView>(find.byType(TerminalTabView)).tabId;
      final field = find.byWidgetPredicate(
        (w) => w is TextField && w.decoration?.hintText == 'Type a command',
      );
      expect(selected(), 'tab-1');
      await tester.enterText(field, 'unsent first draft');
      FocusManager.instance.primaryFocus?.unfocus();
      await tester.pumpAndSettle();
      Future<void> swipeBody(double delta, {bool verifyMotion = false}) async {
        final center = tester.getCenter(find.byType(TerminalView));
        await tester.timedDragFrom(
          center,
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
          expect(find.byType(TerminalTabView), findsOneWidget);
          await tester.pump(const Duration(milliseconds: 60));
          final translation = tester
              .widget<FractionalTranslation>(slide)
              .translation
              .dx;
          expect(translation.abs(), inExclusiveRange(0, .32));
          expect(translation * delta, lessThan(0));
        }
        await tester.pumpAndSettle();
        expect(
          tester
              .widget<FractionalTranslation>(
                find.byKey(const ValueKey('directional-tab-slide')),
              )
              .translation,
          Offset.zero,
        );
      }

      await swipeBody(-130, verifyMotion: true);
      expect(selected(), 'tab-2');
      await tester.enterText(field, 'second draft');
      FocusManager.instance.primaryFocus?.unfocus();
      await tester.pumpAndSettle();
      await swipeBody(-130);
      expect(selected(), 'tab-3');
      expect(find.text('Third terminal').hitTestable(), findsOneWidget);
      await swipeBody(-130);
      expect(selected(), 'tab-3', reason: 'no wrapping at end');
      await swipeBody(130, verifyMotion: true);
      expect(selected(), 'tab-2');
      expect(tester.widget<TextField>(field).controller!.text, 'second draft');
      await swipeBody(130);
      expect(selected(), 'tab-1');
      expect(
        tester.widget<TextField>(field).controller!.text,
        'unsent first draft',
      );
      await swipeBody(25);
      expect(selected(), 'tab-1');
      final cancelled = await tester.startGesture(
        tester.getCenter(find.byType(TerminalView)),
      );
      await cancelled.moveBy(const Offset(-130, 0));
      await tester.pump();
      await cancelled.cancel();
      await tester.pumpAndSettle();
      expect(
        selected(),
        'tab-1',
        reason: 'platform-cancelled swipe never switches',
      );
      expect(find.text('1/3'), findsOneWidget);
      await tester.tap(find.byTooltip('Switch To Direct Input'));
      await tester.pumpAndSettle();
      await swipeBody(-130);
      expect(selected(), 'tab-1');
      await tester.tap(find.byTooltip('Switch To Compose Input'));
      await tester.pumpAndSettle();
      expect(
        tester.widget<TextField>(field).controller!.text,
        'unsent first draft',
      );

      // A text selection, mouse reporting or an alternate screen is not
      // workspace navigation; the title remains a dedicated swipe surface.
      final view = tester.widget<TerminalView>(find.byType(TerminalView));
      view.controller!.setSelection(
        view.terminal.buffer.createAnchor(0, 0),
        view.terminal.buffer.createAnchor(1, 0),
      );
      await tester.pump();
      await swipeBody(-130);
      expect(selected(), 'tab-1');
      view.controller!.clearSelection();
      view.terminal.write('\x1b[?1000h');
      await tester.pumpAndSettle();
      await swipeBody(-130);
      expect(selected(), 'tab-1');
      view.terminal.write('\x1b[?1000l\x1b[?1049h');
      await tester.pumpAndSettle();
      await swipeBody(-130);
      expect(selected(), 'tab-1');
      final title = tester.getCenter(find.text('Workspace'));
      await tester.timedDragFrom(
        title,
        const Offset(-110, 0),
        const Duration(milliseconds: 500),
      );
      await tester.pumpAndSettle();
      expect(selected(), 'tab-2');
      expect(
        client.calls.where(
          (call) =>
              call.startsWith('terminate ') || call.startsWith('removeTab '),
        ),
        isEmpty,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'rapid swipes attach only the final tab and explicit taps bypass delay',
    (tester) async {
      tester.view.physicalSize = const Size(360, 720);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final client = FakeTerminalClient()
        ..tabs = [
          fakeTab(id: 'a', title: 'A'),
          fakeTab(id: 'b', title: 'B'),
          fakeTab(id: 'c', title: 'C'),
        ];
      addTearDown(client.dispose);
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            terminalClientProvider('host-1')
                .overrideWith((ref) async => client),
            workspaceClientProvider('host-1')
                .overrideWith((ref) async => client),
          ],
          child: const MaterialApp(
            home: WorkspaceTabsScreen(
              hostId: 'host-1',
              initialTabId: 'a',
              workspace: WorkspaceSummary(
                id: 'workspace-1',
                projectId: 'project-1',
                name: 'Workspace',
                path: '/repo',
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final container = ProviderScope.containerOf(
        tester.element(find.byType(WorkspaceTabsScreen)),
      );
      final middle = terminalSessionControllerProvider('host-1', 'b');
      List<String> attachedTabs() =>
          client.attachments.map((item) => item.tabId).toList();
      TerminalTabView selected() =>
          tester.widget<TerminalTabView>(find.byType(TerminalTabView));
      Future<void> swipe(Finder target, double delta) async {
        await tester.timedDragFrom(
          tester.getCenter(target),
          Offset(delta, 0),
          const Duration(milliseconds: 50),
        );
        await tester.pump();
      }

      expect(attachedTabs(), ['a']);
      await swipe(find.byType(TerminalView), -120);
      expect(selected().tabId, 'b');
      expect(selected().deferAttachment, isTrue);
      expect(find.text('Switching terminal'), findsOneWidget);
      expect(container.exists(middle), isFalse);
      expect(find.byType(TerminalView), findsNothing);

      // Cold intermediate tabs remain swipeable even before a session exists.
      await swipe(find.text('Switching terminal'), -120);
      expect(selected().tabId, 'c');
      expect(selected().deferAttachment, isTrue);
      expect(attachedTabs(), ['a']);
      await tester.pump(const Duration(milliseconds: 100));
      expect(attachedTabs(), ['a']);
      await tester.pump(const Duration(milliseconds: 40));
      await tester.pumpAndSettle();
      expect(selected().tabId, 'c');
      expect(selected().deferAttachment, isFalse);
      expect(attachedTabs(), ['a', 'c']);
      expect(container.exists(middle), isFalse);

      await swipe(find.byType(TerminalView), 120);
      expect(selected().tabId, 'b');
      expect(selected().deferAttachment, isTrue);
      await tester.tap(find.text('B').hitTestable());
      await tester.pump();
      await tester.pump();
      expect(selected().deferAttachment, isFalse);
      expect(attachedTabs(), ['a', 'c', 'b']);
      await tester.pumpAndSettle();
      expect(attachedTabs(), ['a', 'c', 'b']);

      // Disposing the route while a target is pending never attaches that tab.
      await swipe(find.byType(TerminalView), -120);
      expect(selected().tabId, 'c');
      expect(selected().deferAttachment, isTrue);
      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pump(const Duration(milliseconds: 200));
      expect(attachedTabs(), ['a', 'c', 'b']);
      expect(client.writes, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('New terminal and legacy file search need only one tap', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(360, 720);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final client = FakeTerminalClient()
      ..tabs = [fakeTab(id: 'tab-1', title: 'Terminal 1')]
      ..workspaceFiles = ['src/main.dart'];
    addTearDown(client.dispose);
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          terminalClientProvider('host-1').overrideWith((ref) async => client),
          workspaceClientProvider('host-1').overrideWith((ref) async => client),
        ],
        child: const MaterialApp(
          home: WorkspaceTabsScreen(
            hostId: 'host-1',
            workspace: WorkspaceSummary(
              id: 'workspace-1',
              projectId: 'project-1',
              name: 'Workspace',
              path: '/repo',
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byTooltip('Source Control'), findsNothing);
    await tester.tap(find.byTooltip('New Tab'));
    await tester.pumpAndSettle();
    expect(find.text('Update the Host for Agent tabs'), findsOneWidget);
    await tester.tap(find.text('New Terminal'));
    await tester.pumpAndSettle();
    expect(
      client.calls.where((call) => call.startsWith('create workspace-1 ')),
      hasLength(1),
    );
    expect(
      tester.widget<TerminalTabView>(find.byType(TerminalTabView)).tabId,
      'created-1',
    );

    await tester.tap(find.byTooltip('Open workspace panel'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Browse Files'));
    await tester.pumpAndSettle();
    expect(find.byType(WorkspaceFilePickerSheet), findsOneWidget);
    expect(find.text('src/main.dart'), findsOneWidget);
    expect(client.calls, contains('startWorkspaceQuickOpen workspace-1'));
    Navigator.of(tester.element(find.byType(WorkspaceFilePickerSheet))).pop();
    await tester.pumpAndSettle();
    expect(client.stoppedQuickOpenSessions, hasLength(1));
    await tester.tap(find.byTooltip('Close workspace panel'));
    await tester.pumpAndSettle();
    expect(
      tester.widget<TerminalTabView>(find.byType(TerminalTabView)).tabId,
      'created-1',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('shared pin updates order without changing the active terminal', (
    tester,
  ) async {
    const revision = '2026-12-04T01:02:03.123456789Z';
    final client = _PinClient()
      ..tabs = [
        fakeTab(id: 'tab-1', title: 'Active', updatedAtRevision: revision),
        fakeTab(id: 'tab-2', title: 'Other', updatedAtRevision: revision),
      ];
    addTearDown(client.dispose);
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          terminalClientProvider('host-1').overrideWith((ref) async => client),
          workspaceClientProvider('host-1').overrideWith((ref) async => client),
        ],
        child: const MaterialApp(
          home: WorkspaceTabsScreen(
            hostId: 'host-1',
            workspace: WorkspaceSummary(
              id: 'workspace-1',
              projectId: 'project-1',
              name: 'Workspace',
              path: '/repo',
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(
      tester.widget<TerminalTabView>(find.byType(TerminalTabView)).tabId,
      'tab-1',
    );
    await tester.longPress(find.text('Other'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Pin Tab'));
    await tester.pumpAndSettle();
    expect(client.calls, contains('pin tab-2 true $revision'));
    expect(find.byTooltip('Pinned Tab'), findsOneWidget);
    expect(
      tester.getCenter(find.text('Other')).dx,
      lessThan(tester.getCenter(find.text('Active')).dx),
    );
    expect(
      tester.widget<TerminalTabView>(find.byType(TerminalTabView)).tabId,
      'tab-1',
    );
    await tester.longPress(find.text('Other'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Unpin Tab'));
    await tester.pumpAndSettle();
    expect(client.calls, contains('pin tab-2 false 2026-12-04T01:02:04.000Z'));
    expect(find.byTooltip('Pinned Tab'), findsNothing);
    expect(
      tester.widget<TerminalTabView>(find.byType(TerminalTabView)).tabId,
      'tab-1',
    );
  });

  testWidgets('Shows automatic titles in the tab chip and tab dialogs', (
    tester,
  ) async {
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[
        fakeTab(id: 'tab-1', title: 'Terminal 1', runtimeTitle: 'Initial Task'),
      ];
    addTearDown(client.dispose);

    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          terminalClientProvider('host-1').overrideWith((ref) async => client),
          workspaceClientProvider('host-1').overrideWith((ref) async => client),
        ],
        child: const MaterialApp(
          home: WorkspaceTabsScreen(
            hostId: 'host-1',
            workspace: WorkspaceSummary(
              id: 'workspace-1',
              projectId: 'project-1',
              name: 'Workspace',
              path: '/repo',
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('Initial Task'), findsOneWidget);
    expect(tester.widget<InputChip>(find.byType(InputChip)).avatar, isNull);
    expect(
      find.descendant(
        of: find.byType(AppBar),
        matching: find.byTooltip('Open workspace panel'),
      ),
      findsOneWidget,
    );

    expect(find.byTooltip('More Actions'), findsNothing);
    await tester.tap(find.byTooltip('Open workspace panel'));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Terminal Quick Keys'));
    await tester.pumpAndSettle();
    expect(find.byType(TerminalKeysSettingsScreen), findsOneWidget);
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Close workspace panel'));
    await tester.pumpAndSettle();

    client.emitTerminalTitle(
      workspaceId: 'workspace-1',
      tabId: 'tab-1',
      title: 'Updated Task',
    );
    await tester.pumpAndSettle();
    expect(find.text('Updated Task'), findsOneWidget);

    await tester.tap(find.byTooltip('Close Tab'));
    await tester.pumpAndSettle();
    expect(find.text('Updated Task'), findsNWidgets(2));
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();

    await tester.longPress(find.text('Updated Task'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Rename Tab'));
    await tester.pumpAndSettle();
    final field = tester.widget<TextField>(
      find.descendant(
        of: find.byType(AleraRenameDialog),
        matching: find.byType(TextField),
      ),
    );
    expect(field.controller?.text, 'Updated Task');
  });

  testWidgets('Keeps the tab body mounted while the host connection reloads', (
    tester,
  ) async {
    // Reconnecting used to swap the body for a spinner, which disposed the
    // tab's state along with any pick whose upload was still in flight.
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')];
    addTearDown(client.dispose);
    final reconnect = Completer<void>();
    var connections = 0;

    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          terminalClientProvider('host-1').overrideWith((ref) async {
            connections += 1;
            if (connections > 1) await reconnect.future;
            return client;
          }),
          workspaceClientProvider('host-1').overrideWith((ref) async => client),
        ],
        child: const MaterialApp(
          home: WorkspaceTabsScreen(
            hostId: 'host-1',
            workspace: WorkspaceSummary(
              id: 'workspace-1',
              projectId: 'project-1',
              name: 'Workspace',
              path: '/repo',
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byType(TerminalTabView), findsOneWidget);

    ProviderScope.containerOf(tester.element(find.byType(WorkspaceTabsScreen)))
        .invalidate(terminalClientProvider('host-1'));
    await tester.pump();

    expect(find.byType(TerminalTabView), findsOneWidget);

    reconnect.complete();
    await tester.pumpAndSettle();
    expect(find.byType(TerminalTabView), findsOneWidget);
  });

  testWidgets(
    'desktop Git Graph opens in the tab strip without attaching a PTY',
    (tester) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final runtime = _GraphRuntime();
      final client = _GraphTabClient()
        ..tabs = [
          fakeTab(id: 'term', title: 'Terminal'),
          const WorkspaceTabSummary(
            id: 'graph',
            workspaceId: 'workspace-1',
            kind: 'gitHistory',
            title: 'Commit Graph',
            payload: {},
          ),
          const WorkspaceTabSummary(
            id: 'branch',
            workspaceId: 'workspace-1',
            kind: 'gitHistory',
            title: 'Saved branch',
            payload: {
              'gitHistoryAllBranches': false,
              'gitHistorySelectedRef': 'feature/topic',
            },
          ),
          const WorkspaceTabSummary(
            id: 'file',
            workspaceId: 'workspace-1',
            kind: 'gitHistory',
            title: 'File history',
            payload: {'gitHistoryFilePath': 'src/main.dart'},
          ),
        ];
      addTearDown(client.dispose);
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            terminalClientProvider('host-1')
                .overrideWith((ref) async => client),
            workspaceClientProvider('host-1')
                .overrideWith((ref) async => client),
            hostConnectionControllerProvider.overrideWith2(
              (_) => _GraphConnection(runtime),
            ),
          ],
          child: const MaterialApp(
            home: WorkspaceTabsScreen(
              hostId: 'host-1',
              initialTabId: 'graph',
              selectFallbackTab: false,
              workspace: WorkspaceSummary(
                id: 'workspace-1',
                projectId: 'project-1',
                name: 'Workspace',
                path: '/repo',
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.byType(WorkspaceGitHistoryScreen), findsOneWidget);
      expect(find.byType(TerminalTabView), findsNothing);
      expect(find.text('A real commit'), findsOneWidget);
      expect(runtime.requests, [
        ('workspace-1', MobileGitBranchScope.all, null, 60),
      ]);
      expect(client.attachments, isEmpty);
      expect(find.text('2/4'), findsOneWidget);

      // Graph navigation uses the title to avoid stealing graph lane panning.
      await tester.timedDragFrom(
        tester.getCenter(find.text('Workspace')),
        const Offset(-110, 0),
        const Duration(milliseconds: 500),
      );
      await tester.pumpAndSettle();
      expect(find.text('3/4'), findsOneWidget);
      expect(runtime.requests.skip(1), [
        ('workspace-1', MobileGitBranchScope.all, null, 1),
        ('workspace-1', MobileGitBranchScope.all, 'feature/topic', 60),
      ]);
      expect(client.attachments, isEmpty);

      await tester.timedDragFrom(
        tester.getCenter(find.text('Workspace')),
        const Offset(-110, 0),
        const Duration(milliseconds: 500),
      );
      await tester.pumpAndSettle();
      expect(
        find.textContaining('File history and nested repository graphs'),
        findsOneWidget,
      );
      expect(
        runtime.requests.length,
        3,
        reason: 'do not substitute repository history for file history',
      );
      expect(client.attachments, isEmpty);

      await tester.ensureVisible(find.text('Terminal'));
      await tester.tap(find.text('Terminal'));
      await tester.pumpAndSettle();
      expect(find.byType(TerminalTabView), findsOneWidget);
      expect(client.attachments.map((item) => item.tabId), ['term']);
      await tester.ensureVisible(find.text('Commit Graph'));
      await tester.tap(find.text('Commit Graph'));
      await tester.pumpAndSettle();
      expect(find.byType(WorkspaceGitHistoryScreen), findsOneWidget);
      expect(find.byType(TerminalTabView), findsNothing);
      expect(client.attachments.map((item) => item.tabId), ['term']);
      expect(runtime.requests.last, (
        'workspace-1',
        MobileGitBranchScope.all,
        null,
        60,
      ));
      expect(
        client.calls.where((call) => call.startsWith('terminate ')),
        isEmpty,
      );

      await tester.pumpWidget(const SizedBox.shrink());
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('Renders a commit graph tab chip without a terminal body', (
    tester,
  ) async {
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[
        fakeTab(id: 'tab-1', title: 'Terminal 1'),
        fakeTab(id: 'tab-2', title: 'Commit Graph', kind: 'gitHistory'),
      ];
    addTearDown(client.dispose);

    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          terminalClientProvider('host-1').overrideWith((ref) async => client),
          workspaceClientProvider('host-1').overrideWith((ref) async => client),
        ],
        child: const MaterialApp(
          home: WorkspaceTabsScreen(
            hostId: 'host-1',
            workspace: WorkspaceSummary(
              id: 'workspace-1',
              projectId: 'project-1',
              name: 'Workspace',
              path: '/repo',
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    expect(find.text('Commit Graph'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });
}
