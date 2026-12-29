import 'dart:async';

import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/app/app_navigation.dart';
import 'package:alera_mobile/src/app/theme/alera_theme.dart';
import 'package:alera_mobile/src/features/hosts/application/host_providers.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_gate.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_agent_sheet.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_page.dart';
import 'package:alera_mobile/src/features/push_notifications/domain/push_navigation_intent.dart';
import 'package:alera_mobile/src/features/push_notifications/presentation/push_intent_router.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_accessory_layout_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/presentation/cross_project_tabs_screen.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_tab_view.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_existing_tabs.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_view_prefs.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:xterm2/xterm.dart';

import 'support/fake_terminal_client.dart';
import 'support/memory_accessory_layout_repository.dart';
import 'support/memory_host_repository.dart';

const lead = '00000000-0000-4000-8000-000000000001';
final host = PairedHostProfile(
  id: 'host-1',
  displayName: 'Desk',
  endpoint: 'ws://localhost',
  runtimeId: 'runtime',
  deviceId: 'phone',
  pairedAt: DateTime.utc(2026),
);

WorkspaceSummary workspace(String id) => WorkspaceSummary(
  id: id,
  projectId: 'project-1',
  name: 'Tree $id',
  path: '/repo/$id',
);

/// The Host of the chat, with one Agent in each of three tabs.
class ChatHost implements MobileRuntimeClient {
  ChatHost({this.offers = true, this.waiting = 0});
  final bool offers;
  int waiting;
  int unread = 0;
  final changes = StreamController<MobileRuntimeEvent>.broadcast();
  List<Object?> results = [];
  final asked = <String>[];
  List<WorkspaceTabSummary> tabs = [
    fakeTab(id: 'a', title: 'Codex'),
    fakeTab(id: 'b', title: 'Claude'),
    fakeTab(id: 'c', title: 'Amp', workspaceId: 'workspace-2'),
  ];

  @override
  bool get isConnectionUsable => true;
  @override
  Set<String> get runtimeCapabilities => {
    if (offers) ...{
      mobileManagementCapability,
      mobileRoomsCapability,
      'mobileManagementAttentionV1',
    },
  };
  @override
  Stream<MobileRuntimeEvent> get events => changes.stream;
  @override
  Future<List<WorkspaceSummary>> listWorkspaces() async => [
    workspace('workspace-1'),
    workspace('workspace-2'),
  ];
  @override
  Future<List<WorkspaceTabSummary>> listTabs(String workspaceId) async => [
    for (final tab in tabs)
      if (tab.workspaceId == workspaceId) tab,
  ];

  late final work = [
    for (final (tab, tree) in [
      ('a', 'workspace-1'),
      ('b', 'workspace-1'),
      ('c', 'workspace-2'),
    ])
      {
        'id': tab,
        'title': 'Task $tab',
        'state': 'reported',
        'projectId': 'project-1',
        'workspaceId': tree,
        'workspaceName': 'Tree $tree',
        'profileName': 'Agent $tab',
        'tabId': tab,
        'canBeTold': true,
      },
  ];

  @override
  Future<Object?> request(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]) async {
    final method = type.replaceFirst('mobile.management.', '');
    asked.add(method);
    return switch (method) {
      'access' => {
        'enabled': true,
        'mode': 'control',
        'canControl': true,
        'canReview': false,
        'providers': ['codex'],
        'defaultProvider': 'codex',
        'mcpEnabled': true,
      },
      'attention' => {
        'version': 1,
        'pendingCount': waiting,
        'pendingSessions': [
          if (waiting > 0) {'managementSessionId': lead, 'count': waiting},
        ],
        'results': results,
      },
      'bots' => {'revision': 1, 'schedules': <Object?>[], 'bots': <Object?>[]},
      'rooms' => {
        'rooms': [
          {
            'projectId': 'project-1',
            'name': 'Alera',
            'unread': unread,
            'readSequence': 0,
          },
        ],
        'room': {
          'unread': unread,
          'readSequence': 0,
          'workers': work,
          'start': {'agents': <Object?>[], 'workspaces': <Object?>[]},
        },
      },
      'roomMessages' => {
        'messages': [
          for (final (index, item) in work.indexed)
            {
              'sequence': index + 1,
              'id': 'message-${item['id']}',
              'projectId': 'project-1',
              'author': 'worker',
              'authorName': item['profileName'],
              'assignmentId': item['id'],
              'event': 'reported',
              'text': 'Done ${item['id']}',
              'createdAt': '2026-12-27T10:0$index:00Z',
            },
        ],
        'hasMore': false,
        'chats': <Object?>[],
        'assignments': work,
      },
      'markRoomRead' => _read(),
      _ => {'items': <Object?>[], 'hasMore': false},
    };
  }

  Object _read() {
    unread = 0;
    changed();
    return {'saved': true};
  }

  void changed() => changes.add(
    const MobileRuntimeEvent('roomsChanged', {'projectId': null}),
  );

  @override
  Object? noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _Terminals extends FakeTerminalClient {
  @override
  bool get supportsCodexWorkspaceFiles => true;

  @override
  Future<WorkspaceSidebarSnapshot> workspaceSidebarSnapshot() async =>
      WorkspaceSidebarSnapshot(
        projects: const [
          ProjectSummary(id: 'project-1', name: 'Alera', repoPath: '/repo'),
        ],
        workspaces: [workspace('workspace-1'), workspace('workspace-2')],
        tags: const [],
        activity: const {},
        viewPrefs: const MobileViewPrefs(),
        confirmWorkspaceRemoval: true,
        terminalTabCountByWorkspaceId: const {
          'workspace-1': 2,
          'workspace-2': 1,
        },
      );

  @override
  Future<List<WorkspaceTabSummary>> listTabs(String workspaceId) async => [
    for (final tab in tabs)
      if (tab.workspaceId == workspaceId) tab,
  ];
}

class Connection extends HostConnectionController {
  Connection(this.client);
  final MobileRuntimeClient client;
  @override
  Future<MobileRuntimeClient> build(String hostId) async => client;
}

/// Outlives every page, as the one of the app does.
late WidgetRef appRef;

final entrance = find.byType(ManagementAttentionButton);
final panel = find.byType(ManagementAgentPanel);
final compose = find.byKey(const ValueKey('terminal-compose-field'));

/// Timers of the access checks never settle.
Future<void> settle(WidgetTester tester) async {
  for (var i = 0; i < 12; i++) {
    await tester.pump(const Duration(milliseconds: 60));
  }
}

Future<FakeTerminalClient> show(
  WidgetTester tester, {
  ChatHost? chat,
  Size size = const Size(400, 820),
  String tab = 'a',
  String kind = 'terminal',
}) async {
  chat ??= ChatHost();
  tester.view
    ..viewInsets = FakeViewPadding.zero
    ..physicalSize = size
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  final hosts = MemoryHostRepository();
  await hosts.savePairedHost(host, 'token');
  final terminals = _Terminals()
    ..tabs = [
      fakeTab(id: 'a', title: 'Codex', kind: kind),
      fakeTab(id: 'b', title: 'Claude'),
      fakeTab(id: 'c', title: 'Amp', workspaceId: 'workspace-2'),
    ];
  await tester.pumpWidget(
    ProviderScope(
      key: UniqueKey(),
      overrides: [
        hostRepositoryProvider.overrideWithValue(hosts),
        accessoryLayoutRepositoryProvider.overrideWithValue(
          MemoryAccessoryLayoutRepository(),
        ),
        hostConnectionControllerProvider.overrideWith2(
          (_) => Connection(chat!),
        ),
        terminalClientProvider('host-1').overrideWith((ref) async => terminals),
        workspaceClientProvider('host-1')
            .overrideWith((ref) async => terminals),
      ],
      child: MaterialApp(
        navigatorKey: aleraNavigatorKey,
        builder: (_, child) => Consumer(
          builder: (_, ref, _) {
            appRef = ref;
            return child!;
          },
        ),
        theme: buildAleraMobileDarkTheme(),
        home: const Scaffold(body: Text('List')),
      ),
    ),
  );
  aleraNavigatorKey.currentState!.push(
    MaterialPageRoute<void>(
      builder: (_) => WorkspaceTabsScreen(
        hostId: 'host-1',
        workspace: workspace('workspace-1'),
        initialTabId: tab,
      ),
    ),
  );
  await settle(tester);
  return terminals;
}

Future<void> end(WidgetTester tester) async {
  await tester.pumpWidget(const SizedBox());
  await tester.pump(const Duration(seconds: 5));
}

Future<void> openChat(WidgetTester tester) async {
  await tester.tap(entrance);
  await settle(tester);
  expect(panel, findsOneWidget);
}

/// Alone in its place, whole and at the lower right.
void expectClear(WidgetTester tester, Size size, {double keyboard = 0}) {
  expect(tester.takeException(), isNull);
  final place = tester.getRect(entrance);
  expect(place.width, greaterThanOrEqualTo(48));
  expect(place.height, greaterThanOrEqualTo(48));
  expect(place.right, greaterThan(size.width - 24));
  expect(place.bottom, lessThanOrEqualTo(size.height - keyboard));
  expect(place.top, greaterThan((size.height - keyboard) / 3));
  for (final other in [
    find.byType(TerminalView),
    compose,
    find.byTooltip('Send'),
    find.byTooltip('More terminal keys'),
    find.byTooltip('Expand composer'),
    find.text('Exit'),
    find.byTooltip('Search Terminal'),
    find.byTooltip('Refresh Terminal'),
    find.byTooltip('Switch To Direct Input'),
    find.byTooltip('Switch To Compose Input'),
  ]) {
    for (final element in other.evaluate()) {
      final box = element.renderObject! as RenderBox;
      final rect = box.localToGlobal(Offset.zero) & box.size;
      expect(rect.overlaps(place), isFalse, reason: '$element');
    }
  }
}

void main() {
  for (final (size, keyboard) in [
    (const Size(400, 820), 300.0),
    (const Size(320, 640), 260.0),
    (const Size(820, 390), 160.0),
    (const Size(1100, 800), 300.0),
  ]) {
    testWidgets('a Terminal keeps its place at $size', (tester) async {
      await show(tester, chat: ChatHost(waiting: 2), size: size);
      expect(
        find.descendant(of: entrance, matching: find.text('2')),
        findsOneWidget,
      );
      expectClear(tester, size);
      tester.view.viewInsets = FakeViewPadding(bottom: keyboard);
      await settle(tester);
      expectClear(tester, size, keyboard: keyboard);
      expect(entrance.hitTestable(), findsOneWidget);
      expect(find.byTooltip('Send').hitTestable(), findsOneWidget);
      tester.view.viewInsets = FakeViewPadding.zero;
      await settle(tester);
      await tester.tap(find.byTooltip('Switch To Direct Input'));
      await settle(tester);
      expectClear(tester, size);
      await tester.tap(find.byTooltip('Enter reading mode'));
      await settle(tester);
      expectClear(tester, size);
      await end(tester);
    });

    testWidgets('another tab has a line for it at $size', (tester) async {
      await show(tester, size: size, kind: 'markdownViewer');
      final text = find.textContaining('Invalid or unsupported');
      expect(text, findsOneWidget);
      expectClear(tester, size);
      // A keyboard covers it, so an editor loses nothing.
      tester.view.viewInsets = FakeViewPadding(bottom: keyboard);
      await settle(tester);
      expect(
        tester.getRect(entrance).top,
        greaterThanOrEqualTo(size.height - keyboard),
      );
      expect(tester.takeException(), isNull);
      await end(tester);
    });
  }

  testWidgets('it is hidden when the Host has no chat', (tester) async {
    for (final kind in ['terminal', 'markdownViewer']) {
      await show(tester, chat: ChatHost(offers: false), kind: kind);
      expect(entrance, findsNothing);
      expect(tester.takeException(), isNull);
      await end(tester);
    }
  });

  testWidgets('the Terminal and what is written wait behind the chat', (
    tester,
  ) async {
    final terminals = await show(tester);
    final input = find.descendant(
      of: compose,
      matching: find.byType(TextField),
    );
    final terminal = tester
        .widget<TerminalView>(find.byType(TerminalView))
        .terminal;
    await tester.enterText(input, 'git status');
    await settle(tester);
    final calls = List.of(terminals.calls);
    await openChat(tester);
    // As from the list: the group chat until something else was chosen.
    expect(find.text('Done a'), findsOneWidget);
    // Its keyboard changes nothing behind it.
    tester.view.viewInsets = const FakeViewPadding(bottom: 300);
    await settle(tester);
    final words = find.descendant(of: panel, matching: find.byType(TextField));
    await tester.tap(words.last);
    await settle(tester);
    tester.testTextInput.enterText('for the chat');
    await settle(tester);
    expect(
      tester.widget<TextField>(words.last).controller!.text,
      'for the chat',
    );
    tester.view.viewInsets = FakeViewPadding.zero;
    await settle(tester);
    expect(terminals.calls.where((call) => call != 'probeConnection'), calls);

    Navigator.of(tester.element(panel)).pop();
    await settle(tester);
    expect(panel, findsNothing);
    expect(tester.widget<TextField>(input).controller!.text, 'git status');
    expect(
      tester.widget<TerminalView>(find.byType(TerminalView)).terminal,
      same(terminal),
    );
    expect(terminals.calls.where((call) => call != 'probeConnection'), calls);
    await end(tester);
  });

  testWidgets('a direct Terminal gets nothing that is written in the chat', (
    tester,
  ) async {
    final terminals = await show(tester);
    await tester.tap(find.byTooltip('Switch To Direct Input'));
    await settle(tester);
    await tester.tap(find.byType(TerminalView));
    await settle(tester);
    await openChat(tester);
    await tester.tap(
      find.descendant(of: panel, matching: find.byType(TextField)).last,
    );
    await settle(tester);
    tester.testTextInput.enterText('secret');
    await settle(tester);
    expect(terminals.writes, isEmpty);
    await end(tester);
  });

  Future<void> openAgent(WidgetTester tester, String id) async {
    final card = find.text('Done $id');
    await tester.ensureVisible(card);
    await settle(tester);
    // The button of the card that ends nearest below its text.
    final top = tester.getRect(card).bottom;
    final buttons = find.descendant(
      of: panel,
      matching: find.text('Open Agent'),
    );
    final places =
        [
            for (var i = 0; i < buttons.evaluate().length; i++)
              tester.getCenter(buttons.at(i)),
          ].where((place) => place.dy > top).toList()
          ..sort((a, b) => a.dy.compareTo(b.dy));
    await tester.tapAt(places.first);
    await settle(tester);
  }

  testWidgets('an Agent of the chat opens without piling up pages', (
    tester,
  ) async {
    await show(tester);
    String shown() => tester
        .widget<WorkspaceTabsScreen>(find.byType(WorkspaceTabsScreen))
        .workspace
        .id;
    bool selected(String id) =>
        tester
            .widget<TerminalTabView>(
              find.byWidgetPredicate(
                (widget) => widget is TerminalTabView && widget.active,
              ),
            )
            .tabId ==
        id;
    // Its own tab only closes the chat.
    await openChat(tester);
    await openAgent(tester, 'a');
    expect(panel, findsNothing);
    expect(selected('a'), isTrue);
    // Another tab of the page.
    await openChat(tester);
    await openAgent(tester, 'b');
    expect(panel, findsNothing);
    expect(selected('b'), isTrue);
    // A tab somewhere else takes the place of the page.
    await openChat(tester);
    await openAgent(tester, 'c');
    expect(panel, findsNothing);
    expect(shown(), 'workspace-2');
    aleraNavigatorKey.currentState!.pop();
    await settle(tester);
    expect(find.text('List'), findsOneWidget);
    expect(find.byType(WorkspaceTabsScreen), findsNothing);
    await end(tester);
  });

  testWidgets('the page for tabs of all projects has it as well', (
    tester,
  ) async {
    await show(tester);
    aleraNavigatorKey.currentState!.pushReplacement(
      MaterialPageRoute<void>(
        builder: (_) => CrossProjectTabsScreen(
          hostId: 'host-1',
          initialTabId: 'a',
          initialTerminalSessionId: fakeTab(
            id: 'a',
            title: '',
          ).terminalSessionId,
          initialEntries: [
            for (final (id, tree) in [
              ('a', 'workspace-1'),
              ('c', 'workspace-2'),
            ])
              MobileExistingTabEntry(
                tab: fakeTab(id: id, title: id, workspaceId: tree),
                workspace: workspace(tree),
                projectName: 'Alera',
              ),
          ],
        ),
      ),
    );
    await settle(tester);
    expectClear(tester, const Size(400, 820));
    // A tab of another project is one of its own.
    await openChat(tester);
    await openAgent(tester, 'c');
    expect(panel, findsNothing);
    expect(find.byType(CrossProjectTabsScreen), findsOneWidget);
    expect(
      tester
          .widgetList<TerminalTabView>(find.byType(TerminalTabView))
          .where((view) => view.active)
          .single
          .tabId,
      'c',
    );
    aleraNavigatorKey.currentState!.pop();
    await settle(tester);
    expect(find.text('List'), findsOneWidget);
    await end(tester);
  });

  testWidgets('an Agent whose tab is gone keeps the chat open', (tester) async {
    final chat = ChatHost();
    await show(tester, chat: chat);
    await openChat(tester);
    chat.tabs = [];
    await openAgent(tester, 'b');
    expect(panel, findsOneWidget);
    await end(tester);
  });

  testWidgets('a notice of the group chat opens the group chat', (
    tester,
  ) async {
    await show(tester);
    final intent = PushNavigationIntent.fromData(const {
      'runtimeId': 'runtime',
      'kind': 'roomNotice',
      'notice': 'lost',
      'route': 'groupChat',
      'workspaceId': 'workspace-1',
      'tabId': 'a',
      'messageId': 'message-7',
    });
    // It is kept as JSON until the app is ready.
    final kept = PushNavigationIntent.fromData(intent.toJson());
    expect(kept.eventKind, PushEventKind.roomNotice);
    expect(kept.messageId, 'message-7');
    unawaited(routePushIntent(appRef, kept));
    await settle(tester);
    expect(find.byType(WorkspaceTabsScreen), findsNothing);
    expect(find.byType(MobileManagementAgentSheet), findsNothing);
    expect(find.byType(MobileManagementPage), findsOneWidget);
    expect(find.text('Done a'), findsOneWidget);
    await end(tester);
  });
}
