import 'dart:io';

import 'package:alera/src/features/keyboard/domain/keyboard_action.dart';
import 'package:alera/src/features/keyboard/presentation/keyboard_command_dispatcher.dart';
import 'package:alera/src/features/management_agent/application/management_bot_tabs.dart';
import 'package:alera/src/features/management_agent/application/management_bot_tabs_store.dart';
import 'package:alera/src/features/management_agent/application/management_room_badge.dart';
import 'package:alera/src/features/management_agent/application/management_dock_choice_store.dart';
import 'package:alera/src/features/management_agent/application/management_path_text.dart';
import 'package:alera/src/features/management_agent/presentation/management_agent_dock.dart';
import 'package:alera/src/features/management_agent/presentation/management_bot_chat_tabs.dart';
import 'package:alera/src/features/workbench/presentation/terminal_path_drop.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

const first = '00000000-0000-4000-8000-000000000011';
const second = '00000000-0000-4000-8000-000000000012';
const other = '00000000-0000-4000-8000-000000000013';

final class _Tabs implements ManagementBotTabsRepository {
  _Tabs([this.record = (tabs: const [], activeId: null)]);
  ManagementBotTabsRecord record;
  @override
  Future<ManagementBotTabsRecord> load() async => record;
  @override
  Future<void> save(ManagementBotTabsRecord record) async =>
      this.record = record;
}

final class _Choice implements ManagementDockChoiceRepository {
  String? id;
  int saves = 0;
  @override
  Future<String?> load() async => id;
  @override
  Future<void> save(String? sessionId) async {
    id = sessionId;
    saves++;
  }
}

final class _Host implements RuntimeHostClient {
  final requests = <String>[];
  final ids = [first, second, other];
  final archived = <String>{};
  final projects = ['app', 'site'];
  final pending = <String>[];

  Map<String, Object?> _row(Object? id) => {
    'record': {
      'id': id,
      'title': 'Chat $id',
      'provider': 'codex',
      'revision': 1,
      'archived': archived.contains(id),
    },
    'live': {'phase': 'stopped'},
    'canResume': true,
  };

  @override
  Stream<RuntimeHostEvent> get runtimeEvents => const Stream.empty();

  @override
  Future<Object?> runtimeRequest(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]) async {
    requests.add(type);
    return switch (type) {
      'managementAgent.sessions' => {'items': ids.map(_row).toList()},
      'managementAgent.sessionStatus' => _row(payload['managementSessionId']),
      'managementAgent.sessionHistory' => {'items': [], 'hasMore': false},
      'managementAgent.attention' => {
        'version': 1,
        'pendingCount': pending.length,
        'pendingSessions': [
          for (final id in pending) {'managementSessionId': id, 'count': 1},
        ],
        'results': [],
      },
      'managementAgent.bots' => {'revision': 1, 'bots': [], 'schedules': []},
      'managementAgent.rooms' => {
        'rooms': [
          for (final id in projects)
            {'projectId': id, 'name': id.toUpperCase()},
        ],
      },
      'managementAgent.roomMessages' => {
        'messages': [],
        'hasMore': false,
        'assignments': [],
        'chats': [],
      },
      _ => throw StateError('Unexpected $type'),
    };
  }
}

/// The work area and the dock as the shell arranges them, with a worktree row
/// and a Terminal that also accept path drags.
class _WorkArea extends ConsumerWidget {
  const _WorkArea({required this.path, required this.terminalDrops});
  final String path;
  final List<String> terminalDrops;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final tabs = ref.read(managementBotTabsProvider.notifier);
    final state = ref.watch(managementBotTabsProvider);
    return Scaffold(
      body: Column(
        children: [
          TerminalPathDraggable<TerminalPathDragData>(
            data: TerminalPathDragData(paths: [path]),
            feedback: const SizedBox(width: 10, height: 10),
            child: const SizedBox(
              width: 100,
              height: 30,
              child: Text('worktree'),
            ),
          ),
          DragTarget<TerminalPathDragPayload>(
            onAcceptWithDetails: (details) =>
                terminalDrops.addAll(details.data.paths),
            builder: (_, _, _) =>
                const SizedBox(width: 300, height: 30, child: Text('terminal')),
          ),
          const SizedBox(height: 44, child: ManagementBotTabStrip()),
          Expanded(
            child: state.visible
                ? const ManagementBotChatPage()
                : const Text('workspace'),
          ),
          ManagementAgentDock(
            onShowChat: tabs.open,
            onShowRoom: () => tabs.open(ManagementBotTab.roomId),
          ),
        ],
      ),
    );
  }
}

final _room = find.byKey(const Key('management-room-input'));
final _chat = find.byKey(const Key('management-chat-tab'));
Finder _input(String id) => find.byKey(ValueKey('management-agent-input-$id'));

ManagementOpenFile _file(String id, {String? name}) => ManagementOpenFile(
  id: id,
  name: name ?? '$id.txt',
  view: Text('content of $id'),
);

void main() {
  late _Host host;
  late _Tabs store;
  late _Choice choice;
  late ProviderContainer container;
  late List<String> terminalDrops;
  setUp(() {
    host = _Host();
    store = _Tabs();
    choice = _Choice();
    terminalDrops = [];
  });

  ManagementBotTabs tabs() =>
      container.read(managementBotTabsProvider.notifier);

  /// The one that the pinned tab holds.
  String chat() => container.read(managementBotTabsProvider).chat;

  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 8; i++) {
      await tester.pump(const Duration(milliseconds: 60));
    }
  }

  Future<void> pump(
    WidgetTester tester, {
    String path = r'C:\work\repo',
    Size size = const Size(1000, 900),
  }) async {
    tester.view.physicalSize = size;
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    container = ProviderContainer(
      overrides: [
        runtimeHostClientProvider.overrideWithValue(host),
        managementBotTabsRepositoryProvider.overrideWithValue(store),
        managementDockChoiceRepositoryProvider.overrideWithValue(choice),
      ],
    );
    addTearDown(container.dispose);
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: MaterialApp(
          home: _WorkArea(path: path, terminalDrops: terminalDrops),
        ),
      ),
    );
    await settle(tester);
  }

  Future<void> close(WidgetTester tester) async {
    await tester.pumpWidget(const SizedBox());
    await tester.pump(const Duration(seconds: 5));
  }

  Future<void> chooseInDock(WidgetTester tester, String id) async {
    await tester.tap(find.byKey(const Key('management-session-selector')));
    await settle(tester);
    await tester.tap(find.text('Chat $id').last);
    await settle(tester);
  }

  String draft(WidgetTester tester, String id) =>
      tester.widget<TextField>(_input(id)).controller!.text;

  testWidgets('the page changes between chats and keeps their drafts', (
    tester,
  ) async {
    await pump(tester);
    tabs()
      ..open(first, label: 'Scout')
      ..open(second, label: 'Helper')
      ..open(first);
    await settle(tester);
    // The work area has one chat, and the list beside it leads to the others.
    expect(chat(), first);
    expect(chat(), isNot(second));
    expect(_input(first), findsOneWidget);
    await tester.enterText(_input(first), 'half written');
    await tester.tap(find.byKey(const ValueKey(second)));
    await settle(tester);
    expect(chat(), second);
    expect(chat(), isNot(first));
    expect(_input(second), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey(first)));
    await settle(tester);
    expect(draft(tester, first), 'half written');

    // Leaving the page, as a Project switch does, keeps the tab and draft.
    tabs().showWorkspace();
    await settle(tester);
    expect(find.text('workspace'), findsOneWidget);
    expect(chat(), first);
    await tester.tap(_chat);
    await settle(tester);
    expect(draft(tester, first), 'half written');

    host.requests.clear();
    tabs().showWorkspace();
    await settle(tester);
    expect(find.text('workspace'), findsOneWidget);
    expect(
      host.requests.where(
        (type) => RegExp('stop|cancel|update|delete').hasMatch(type),
      ),
      isEmpty,
    );
    tabs().open(first);
    await settle(tester);
    expect(draft(tester, first), 'half written');
    await close(tester);
  });

  testWidgets('the shortcut opens the dock to write and closes it again', (
    tester,
  ) async {
    await pump(tester);
    final before = FocusNode();
    addTearDown(before.dispose);
    tester
        .state<NavigatorState>(find.byType(Navigator))
        .push(
          PageRouteBuilder<void>(
            opaque: false,
            pageBuilder: (_, _, _) => Align(
              alignment: Alignment.topRight,
              child: Focus(focusNode: before, child: const SizedBox()),
            ),
          ),
        );
    await settle(tester);
    before.requestFocus();
    await tester.pump();
    final dock = tester.element(find.byType(ManagementAgentDock));
    void press() => KeyboardCommandDispatcher(
      ref: dock as WidgetRef,
      context: dock,
    ).dispatch(KeyboardActionId.toggleManagementAgent);

    // First the group chat, then a conversation in its place.
    for (final input in [_room, _input(first)]) {
      press();
      await settle(tester);
      expect(tester.widget<TextField>(input).focusNode!.hasFocus, isTrue);
      await tester.enterText(input, 'kept');
      press();
      await settle(tester);
      expect(input, findsNothing);
      expect(before.hasPrimaryFocus, isTrue);
      press();
      await settle(tester);
      expect(tester.widget<TextField>(input).controller!.text, 'kept');
      press();
      await settle(tester);
      tabs().memory
        ..selectedId = first
        ..selectedRoom = null;
    }
    await close(tester);
  });

  testWidgets('the dock opens with the group chat and then the last choice', (
    tester,
  ) async {
    await pump(tester);
    final dock = find.byKey(const Key('management-agent-dock'));
    await tester.tap(dock);
    await settle(tester);
    expect(_room, findsOneWidget);
    // Only a person chooses.
    expect(choice.saves, 0);
    await chooseInDock(tester, second);
    expect(_input(second), findsOneWidget);
    expect(choice.id, second);
    await tester.tap(dock);
    await settle(tester);
    await tester.tap(dock);
    await settle(tester);
    expect(_input(second), findsOneWidget);
    await close(tester);

    // Alera starts again.
    await pump(tester);
    await tester.tap(dock);
    await settle(tester);
    expect(_input(second), findsOneWidget);
    // The page of the main work area has its own choice.
    tabs().open(first);
    await settle(tester);
    expect(_input(first), findsOneWidget);
    expect(_input(second), findsOneWidget);
    expect(choice.id, second);
    await close(tester);

    // It is gone.
    host.ids.remove(second);
    await pump(tester);
    await tester.tap(dock);
    await settle(tester);
    expect(_room, findsOneWidget);
    expect(_input(first), findsNothing);
    await close(tester);

    // Back to the group chat on purpose.
    host.ids.add(second);
    await pump(tester);
    await tester.tap(dock);
    await settle(tester);
    expect(_input(second), findsOneWidget);
    await tester.tap(find.byKey(const Key('management-session-selector')));
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-room-entrance')));
    await settle(tester);
    expect(_room, findsOneWidget);
    expect(choice.id, isNull);
    await close(tester);
  });

  testWidgets('the dock leaves the group chat to the page that shows it', (
    tester,
  ) async {
    await pump(tester);
    tabs().open(ManagementBotTab.roomId);
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-agent-dock')));
    await settle(tester);
    expect(find.byType(ManagementAgentPanel), findsNWidgets(2));
    expect(_room, findsOneWidget);
    await tester.tap(find.byKey(const Key('management-agent-dock')));
    await settle(tester);
    tabs().showWorkspace();
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-agent-dock')));
    await settle(tester);
    expect(_room, findsOneWidget);
    await close(tester);
  });

  testWidgets('the badge leads to the chat that waits', (tester) async {
    host.pending.add(second);
    await pump(tester);
    await tester.tap(find.byKey(const Key('management-agent-dock')));
    await settle(tester);
    expect(_input(second), findsOneWidget);
    expect(choice.id, second);
    await close(tester);
  });

  test('the choice of the dock survives a restart', () async {
    final folder = await Directory.systemTemp.createTemp('bot-dock');
    addTearDown(() => folder.delete(recursive: true));
    final disk = ManagementDockChoiceStore(() async => folder);
    expect(await disk.load(), isNull);
    await disk.save(first);
    expect(await disk.load(), first);
    await disk.save(null);
    expect(await disk.load(), isNull);
    final file = folder.listSync().single as File;
    await file.writeAsString('{"version":1,"sessionId":"../x"}');
    expect(await disk.load(), isNull);
    await file.writeAsString('{"version":2}');
    await expectLater(disk.load(), throwsFormatException);
  });

  testWidgets('the dock never edits the chat that the work area shows', (
    tester,
  ) async {
    await pump(tester);
    await tester.tap(find.byKey(const Key('management-agent-dock')));
    await settle(tester);
    await chooseInDock(tester, first);
    expect(_input(first), findsOneWidget);
    await tester.enterText(_input(first), 'from the dock');

    tabs().open(first);
    await settle(tester);
    // The draft moved along and the dock shows something else.
    expect(_input(first), findsOneWidget);
    expect(draft(tester, first), 'from the dock');
    expect(_input(second), findsOneWidget);

    tabs().showWorkspace();
    await settle(tester);
    expect(_input(first), findsNothing);
    await tester.tap(find.byKey(const Key('management-session-selector')));
    await settle(tester);
    await tester.tap(find.text('Chat $first'));
    await settle(tester);
    // Behind the Workspace it stays in the dock, and its draft goes along.
    expect(container.read(managementBotTabsProvider).visible, isFalse);
    expect(find.text('workspace'), findsOneWidget);
    expect(draft(tester, first), 'from the dock');
    await tester.enterText(_input(first), 'changed in the dock');
    await tester.tap(_chat);
    await settle(tester);
    expect(draft(tester, first), 'changed in the dock');
    expect(_input(second), findsOneWidget);
    await close(tester);
  });

  testWidgets('the group chat moves from the dock to a tab with its draft', (
    tester,
  ) async {
    await pump(tester);
    await tester.tap(find.byKey(const Key('management-agent-dock')));
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-session-selector')));
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-room-entrance')));
    await settle(tester);
    final input = find.byKey(const Key('management-room-input'));
    await tester.enterText(input, 'half written');
    await tester.tap(find.byKey(const Key('management-room-open-tab')));
    await settle(tester);
    const id = ManagementBotTab.roomId;
    // The dock is closed and the page takes over.
    expect(find.byType(ManagementAgentPanel), findsOneWidget);
    expect(chat(), id);
    expect(tester.widget<TextField>(input).controller!.text, 'half written');
    expect(store.record.activeId, id);
    await close(tester);
  });

  testWidgets('the page of the group chat lists the conversations', (
    tester,
  ) async {
    await pump(tester);
    tabs().open(ManagementBotTab.roomId);
    await settle(tester);
    final input = find.byKey(const Key('management-room-input'));
    final page = find.byType(ManagementAgentPanel);
    Finder row(String id) => find.byKey(ValueKey(id));
    expect(input, findsOneWidget);
    expect(find.byTooltip('Collapse'), findsNothing);
    expect(find.byTooltip('Expand panel'), findsNothing);
    expect(find.byKey(const Key('management-room-open-tab')), findsNothing);
    expect(find.byTooltip('Settings'), findsOneWidget);
    expect(
      tester.getCenter(find.byKey(const Key('management-room-entrance'))).dy,
      lessThan(tester.getCenter(row(first)).dy),
    );
    // The filter is at the left of the group chat, the lead at the right.
    expect(
      tester.getCenter(find.byKey(const Key('management-room-project'))).dx,
      lessThan(tester.getCenter(page).dx),
    );
    await tester.enterText(input, 'to everyone');

    await tester.tap(row(first));
    await settle(tester);
    expect(input, findsNothing);
    expect(container.read(managementBotTabsProvider).activeId, first);
    // The same list stays beside it.
    expect(row(second), findsOneWidget);
    await tester.enterText(_input(first), 'half written');
    // The dock shows another one, and hands this one back to the page.
    await tester.tap(find.byKey(const Key('management-agent-dock')));
    await settle(tester);
    expect(_input(first), findsOneWidget);
    expect(input, findsOneWidget);
    await tester.tap(find.byKey(const Key('management-session-selector')));
    await settle(tester);
    await tester.tap(find.text('Chat $first').last);
    await settle(tester);
    expect(page, findsOneWidget);
    expect(draft(tester, first), 'half written');

    // It comes back to where it was.
    tabs().showWorkspace();
    await settle(tester);
    expect(page, findsNothing);
    tabs().open(first);
    await settle(tester);
    expect(draft(tester, first), 'half written');
    await tester.tap(find.byKey(const Key('management-room-entrance')));
    await settle(tester);
    expect(tester.widget<TextField>(input).controller!.text, 'to everyone');

    // Now the dock may show it.
    await tester.tap(find.byKey(const Key('management-agent-dock')));
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-session-selector')));
    await settle(tester);
    await tester.tap(find.text('Chat $first').last);
    await settle(tester);
    expect(draft(tester, first), 'half written');
    expect(input, findsOneWidget);

    await close(tester);
  });

  testWidgets('restart restores the last chat without covering the work area', (
    tester,
  ) async {
    store = _Tabs((
      tabs: const [
        ManagementBotTab(first, 'Scout'),
        ManagementBotTab(second, 'Helper'),
      ],
      activeId: second,
    ));
    host.ids.remove(second);
    await pump(tester);
    expect(chat(), isNot(first));
    expect(find.text('workspace'), findsOneWidget);
    await tester.tap(_chat);
    await settle(tester);
    // A missing chat is explained and never replaced by another one.
    expect(find.textContaining('archived or removed'), findsOneWidget);
    expect(_input(second), findsNothing);
    expect(_input(first), findsNothing);
    await close(tester);
  });

  testWidgets('a dropped worktree is inserted at the caret and not sent', (
    tester,
  ) async {
    const path = r'C:\工作 區\my repo';
    await pump(tester, path: path);
    tabs().open(first);
    await settle(tester);
    await tester.enterText(_input(first), 'Look at please');
    tester.widget<TextField>(_input(first)).controller!.selection =
        const TextSelection.collapsed(offset: 8);
    Future<void> drag(Offset target) async {
      final gesture = await tester.startGesture(
        tester.getCenter(find.text('worktree')),
      );
      await gesture.moveBy(const Offset(30, 0));
      await gesture.moveTo(target);
      await tester.pump();
      await gesture.up();
      await settle(tester);
    }

    host.requests.clear();
    await drag(tester.getCenter(_input(first)));
    expect(draft(tester, first), 'Look at `$path` please');
    expect(tester.widget<TextField>(_input(first)).focusNode!.hasFocus, isTrue);
    expect(host.requests, isNot(contains('managementAgent.prompt')));
    expect(terminalDrops, isEmpty);

    await drag(tester.getCenter(find.text('terminal')));
    expect(terminalDrops, [path]);
    expect(draft(tester, first), 'Look at `$path` please');

    host.archived.add(first);
    await tester.pump(const Duration(seconds: 3));
    await settle(tester);
    await drag(tester.getCenter(_input(first)));
    expect(draft(tester, first), 'Look at `$path` please');
    await close(tester);
  });

  testWidgets('closing a tab leads back to what was shown before', (
    tester,
  ) async {
    await pump(tester);
    Finder closeOf(String id) => find.descendant(
      of: find.byKey(ValueKey('management-file-tab-$id')),
      matching: find.byType(IconButton),
    );
    ManagementBotTabsState state() => container.read(managementBotTabsProvider);
    // The pinned one has nothing to close it with.
    expect(_chat, findsOneWidget);
    expect(state().visible, isFalse);

    tabs()
      ..showWorkspace('t1')
      ..showChat()
      ..openFile(_file('a'))
      ..openFile(_file('b'));
    await settle(tester);
    expect(find.text('content of b'), findsOneWidget);
    expect(_room, findsNothing);
    // Asking for the same file again does not open it twice.
    tabs().openFile(_file('a'));
    await settle(tester);
    expect(state().files, hasLength(2));
    await tester.tap(closeOf('a'));
    await settle(tester);
    expect(state().fileId, 'b');
    // Closing one that is not shown changes nothing else.
    tabs().openFile(_file('c'));
    await settle(tester);
    await tester.tap(closeOf('b'));
    await settle(tester);
    expect(find.text('content of c'), findsOneWidget);
    await tester.tap(closeOf('c'));
    await settle(tester);
    expect(state().showsChat, isTrue);
    expect(_room, findsOneWidget);

    // From a file of the Workspace back to the chat, which counts as a tab.
    tabs().showWorkspace('t2');
    expect(tabs().returnFrom('t2'), isTrue);
    expect(state().showsChat, isTrue);
    // From one tab of the Workspace to another one is up to the Workspace.
    tabs()
      ..showWorkspace('t1')
      ..showWorkspace('t3');
    expect(tabs().returnFrom('t3'), isFalse);
    expect(state().visible, isFalse);
    // A file that was opened over a Terminal leads back to it.
    tabs().openFile(_file('d'));
    await settle(tester);
    await tester.tap(closeOf('d'));
    await settle(tester);
    expect(find.text('workspace'), findsOneWidget);
    await close(tester);
  });

  testWidgets('the pinned tab counts what is new or waits', (tester) async {
    await pump(tester);
    expect(container.read(managementRoomBadgeProvider), 0);
    ManagementRoomState room(int unread, int waiting) =>
        ManagementRoomState.fromJson({
          'unread': unread,
          'workers': [
            for (var i = 0; i < waiting; i++)
              {
                'id': '$i',
                'title': 'Task',
                'state': 'needsInput',
                'projectId': 'app',
                'workspaceId': 'app',
              },
          ],
        });
    expect(managementRoomBadgeCount(null), 0);
    expect(managementRoomBadgeCount(room(3, 1)), 3);
    expect(managementRoomBadgeCount(room(0, 2)), 2);
    await close(tester);
  });

  testWidgets('a narrow window still fits the tabs and the chat', (
    tester,
  ) async {
    await pump(tester, size: const Size(330, 480));
    tabs()
      ..open(first, label: 'A very long Bot name that does not fit anywhere')
      ..open(second, label: 'Another very long Bot name');
    await settle(tester);
    for (var i = 0; i < 6; i++) {
      tabs().openFile(_file('$i', name: 'a rather long name $i.txt'));
    }
    await settle(tester);
    expect(
      tester.getSize(find.byKey(const Key('management-bot-tab-strip'))).width,
      lessThanOrEqualTo(330),
    );
    expect(find.text('content of 5'), findsOneWidget);
    await tester.tap(_chat);
    await settle(tester);
    expect(_input(second), findsOneWidget);
    expect(tester.takeException(), isNull);
    await close(tester);
  });

  test('paths are plain text and keep the draft around the caret', () {
    TextEditingValue at(String text, int offset) => TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: offset),
    );
    expect(managementPathText('/a/b'), '/a/b');
    expect(managementPathText('/a b'), '`/a b`');
    expect(managementPathText('/a `b'), '"/a `b"');
    expect(insertManagementPaths(at('', 0), ['/a']).text, '/a ');
    final joined = insertManagementPaths(at('seeand go', 3), ['/a', '/b c']);
    expect(joined.text, 'see /a `/b c` and go');
    expect(joined.selection.baseOffset, 14);
    expect(insertManagementPaths(at('x', 1), const []).text, 'x');
  });

  test('saved tabs survive a restart and refuse damaged content', () async {
    final folder = await Directory.systemTemp.createTemp('bot-tabs');
    addTearDown(() => folder.delete(recursive: true));
    final disk = ManagementBotTabsStore(() async => folder);
    expect((await disk.load()).tabs, isEmpty);
    await disk.save((
      tabs: const [ManagementBotTab(first, 'Scout 偵察')],
      activeId: first,
    ));
    final loaded = await disk.load();
    expect(loaded.activeId, first);
    expect(loaded.tabs.single.label, 'Scout 偵察');
    expect(
      ManagementBotTabsStore.decode(
        '{"version":1,"activeId":"x","tabs":[{"id":"../x"},{"id":"$first"},{"id":"$first"}]}',
      ).tabs,
      hasLength(1),
    );
    // Tabs from when each project had its own group.
    final joined = ManagementBotTabsStore.decode(
      '{"version":1,"activeId":"room:b","tabs":[{"id":"room:a","label":"A"},{"id":"room:b"}]}',
    );
    expect(joined.tabs.single.sessionId, ManagementBotTab.roomId);
    expect(joined.activeId, ManagementBotTab.roomId);
    expect(
      () => ManagementBotTabsStore.decode('{"version":2}'),
      throwsFormatException,
    );
  });
}
