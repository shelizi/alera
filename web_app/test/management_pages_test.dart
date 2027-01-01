import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/management_client.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/theme/alera_web_theme.dart';
import 'package:alera_web/src/features/management/application/file_saver.dart';
import 'package:alera_web/src/features/management/application/management_access.dart';
import 'package:alera_web/src/features/management/application/open_chats.dart';
import 'package:alera_web/src/features/management/presentation/bots_section.dart';
import 'package:alera_web/src/features/management/presentation/chat_tabs.dart';
import 'package:alera_web/src/features/management/presentation/open_chat_page.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/link_opener.dart';
import 'package:alera_web/src/features/workbench/application/terminal_transfer.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_layout.dart';
import 'package:alera_web/src/features/workbench/presentation/path_drag.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

const _botId = '00000000-0000-4000-8000-000000000001';
const _home = '00000000-0000-4000-8000-000000000011';

class _Client extends Fake implements MobileRuntimeClient {
  @override
  DateTime? lastActivityAt;

  _Client(this.mode);
  String mode;
  Map<String, Object?> room = {
    'unread': 0,
    'features': ['attachments'],
  };
  List<Object?> agents = [];
  final followedAgents = <Map<String, Object?>>[];

  /// What the question about access ends with instead of an answer.
  Object? failure;

  /// Whether the question about access is left without an answer.
  bool silent = false;

  /// Holds back an answer the Host already gave.
  Future<void>? delay;

  /// Whether the Host says when access changed.
  bool tellsOfChanges = false;
  void tellOfChange() =>
      sent.add(const MobileRuntimeEvent(mobileManagementAccessChanged, {}));
  @override
  bool isConnectionUsable = true;
  final calls = <String>[];
  final sent = StreamController<MobileRuntimeEvent>.broadcast();
  List<Object?> bots = [
    const ManagementBot(
      id: _botId,
      name: 'Scout',
      purpose: 'Watch CI',
      sessionIds: [_home],
      ownSessionIds: [_home],
      sharesPurpose: true,
    ).toJson(),
  ];

  static const _session = {
    'record': {
      'id': _home,
      'title': 'Scout',
      'provider': 'codex',
      'revision': 1,
      'archived': false,
    },
    'live': {'phase': 'stopped'},
  };

  @override
  Set<String> get runtimeCapabilities => {
    mobileManagementCapability,
    mobileBotsCapability,
    mobileRoomsCapability,
    if (tellsOfChanges) mobileManagementAccessEventsCapability,
  };

  @override
  Stream<MobileRuntimeEvent> get events => sent.stream;

  @override
  Future<Object?> request(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]) async {
    final method = type.replaceFirst('mobile.management.', '');
    calls.add(method);
    final mode = this.mode;
    if (method == 'access') {
      if (delay case final delay?) await delay;
      if (failure case final failure?) throw failure;
      if (silent) {
        return Completer<Object?>().future.timeout(timeout!);
      }
    }
    return switch (method) {
      'access' => {
        'enabled': mode != 'disabled',
        'mode': mode,
        'canControl': mode == 'control' || mode == 'review',
        'canReview': mode == 'review',
        'providers': ['codex'],
        'defaultProvider': 'codex',
        'mcpEnabled': true,
      },
      'bots' || 'saveBots' => {
        'revision': 1,
        'bots': bots = payload['bots'] as List? ?? bots,
        'schedules': <Object?>[],
      },
      'sessions' => {
        'items': [_session],
      },
      'rooms' => {
        'rooms': [
          {'projectId': 'project', 'name': 'Alera'},
        ],
        'room': room,
      },
      'sessionStatus' => _session,
      'roomAgents' => {'agents': agents},
      'followRoomAgent' => _followRoomAgent(payload),
      _ => {'items': <Object?>[], 'hasMore': false},
    };
  }

  Map<String, Object?> _followRoomAgent(Map<String, Object?> payload) {
    followedAgents.add(payload);
    final tab = payload['tabId'];
    agents = [
      for (final agent in agents)
        if (agent is Map<String, Object?> && agent['tabId'] == tab)
          {...agent, 'link': 'followed', 'assignmentId': 'added-$tab'}
        else
          agent,
    ];
    return {'agents': agents};
  }
}

class _File(@override final String name, final List<int> bytes)
    implements LocalFile {
  @override
  int get size => bytes.length;
  @override
  Stream<List<int>> read() => .value(bytes);
}

/// Stands for the browser, which hands over files.
class _Transfer implements TerminalTransfer {
  bool Function()? isCurrent;
  bool Function()? acceptsPaste;
  void Function(List<LocalFile> files)? onFiles;
  void Function(bool over)? onHover;

  @override
  void pick() {}
  @override
  Future<List<LocalFile>> choose() async => const [];
  @override
  void Function() receive({
    required bool Function() isCurrent,
    required bool Function() acceptsPaste,
    void Function(String text)? onText,
    required void Function(List<LocalFile> files) onFiles,
    void Function(bool over)? onHover,
  }) {
    this
      ..isCurrent = isCurrent
      ..acceptsPaste = acceptsPaste
      ..onFiles = onFiles
      ..onHover = onHover;
    return () => this.isCurrent = null;
  }
}

final _transfer = _Transfer();

final _shown = ValueNotifier(true);
final _openedLinks = <Uri>[];

class _Layouts implements WorkbenchLayoutStore {
  @override
  String? read() => null;
  @override
  void write(String layout) {}
}

class _Connection(final MobileRuntimeClient client) extends HostConnection {
  static late _Connection latest;

  @override
  Future<MobileRuntimeClient> build(String runtimeId) async {
    latest = this;
    return client;
  }

  void fail(Object error) => state = AsyncError(error, StackTrace.current);
}

Future<ProviderContainer> _pump(
  WidgetTester tester,
  _Client client,
  Widget page,
) async {
  tester.view
    ..physicalSize = const Size(1200, 800)
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  _shown.value = true;
  final container = ProviderContainer(
    overrides: [
      hostConnectionProvider.overrideWith2((_) => _Connection(client)),
      workbenchLayoutStoreProvider.overrideWithValue(_Layouts()),
      terminalTransferProvider.overrideWithValue(_transfer),
      fileSaverProvider.overrideWithValue((_, _) {}),
      linkOpenerProvider.overrideWithValue(_openedLinks.add),
    ],
  );
  addTearDown(container.dispose);
  await tester.pumpWidget(
    UncontrolledProviderScope(
      container: container,
      child: MaterialApp(
        theme: buildAleraWebTheme(),
        home: Scaffold(
          body: ValueListenableBuilder(
            valueListenable: _shown,
            builder: (_, shown, _) => shown ? page : const SizedBox.shrink(),
          ),
        ),
      ),
    ),
  );
  await _settle(tester);
  return container;
}

/// Progress indicators and the access timer never settle on their own.
Future<void> _settle(WidgetTester tester) async {
  for (var i = 0; i < 8; i++) {
    await tester.pump(const Duration(milliseconds: 100));
  }
}

final _bot = find.byKey(const ValueKey('bot-$_botId'));

/// Leaves the page at the end, which has to stop everything it started.
void _testPage(String name, Future<void> Function(WidgetTester) body) =>
    testWidgets(name, (tester) async {
      await body(tester);
      _shown.value = false;
      await _settle(tester);
      // As on a computer: on a phone Enter ends a line.
    }, variant: TargetPlatformVariant.only(.windows));

Finder _badge(String count) =>
    find.descendant(of: find.byType(ChatTab), matching: find.text(count));

void main() {
  final chat = Column(
    crossAxisAlignment: .start,
    children: [
      const ChatTab(runtimeId: 'runtime'),
      Expanded(
        child: OpenChatPage(
          runtimeId: 'runtime',
          workspacePath: r'C:\work\app',
          onOpenTerminal: (_, {tabId}) {},
        ),
      ),
    ],
  );
  final page = Row(
    children: [
      const SizedBox(
        width: 300,
        child: BotsSection(runtimeId: 'runtime', maxListHeight: 400),
      ),
      Expanded(child: chat),
    ],
  );
  const input = ValueKey('management-agent-input-$_home');

  _testPage('nothing is asked for without access', (tester) async {
    final client = _Client('disabled');
    await _pump(tester, client, page);
    expect(find.text(mobileManagementDisabledMessage), findsNWidgets(2));
    expect(client.calls.toSet(), {'access'});
  });

  _testPage('a Bot opens beside the list', (tester) async {
    await _pump(tester, _Client('control'), page);
    expect(_bot, findsOneWidget);
    await tester.tap(_bot);
    await _settle(tester);
    expect(_bot, findsOneWidget);
    expect(find.byKey(input), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  _testPage('a Bot is pinned from its menu', (tester) async {
    final client = _Client('control');
    await _pump(tester, client, page);
    await tester.tap(_bot, buttons: kSecondaryButton);
    await _settle(tester);
    await tester.tap(find.text('Pin Bot'));
    await _settle(tester);
    expect((client.bots.single! as Map)['pinned'], isTrue);
  });

  _testPage('the home chat has the name of its Bot and renames it', (
    tester,
  ) async {
    final client = _Client('control');
    await _pump(tester, client, page);
    final home = find.byKey(const ValueKey('bot-chat-$_home'));
    expect(home, findsNothing);
    await tester.tap(_bot);
    await _settle(tester);
    // It is listed although it is the only chat.
    expect(
      find.descendant(of: home, matching: find.text('Scout')),
      findsOneWidget,
    );
    expect(
      find.descendant(of: home, matching: find.byTooltip('Home Chat · Codex')),
      findsOneWidget,
    );
    await tester.tap(home, buttons: kSecondaryButton);
    await _settle(tester);
    await tester.tap(find.text('Rename Chat'));
    await _settle(tester);
    final field = find.descendant(
      of: find.byType(Dialog),
      matching: find.byType(TextField),
    );
    expect(tester.widget<TextField>(field).controller!.text, 'Scout');
    await tester.enterText(field, 'Ranger');
    await tester.testTextInput.receiveAction(.done);
    await _settle(tester);
    expect((client.bots.single! as Map)['name'], 'Ranger');
    // A Host before this keeps the old title of the chat itself.
    for (final row in [_bot, home]) {
      expect(
        find.descendant(of: row, matching: find.text('Ranger')),
        findsOneWidget,
      );
    }
    expect(client.calls, isNot(contains('updateSession')));
  });

  _testPage('reading alone changes nothing', (tester) async {
    final client = _Client('readOnly');
    await _pump(tester, client, page);
    expect(find.textContaining('can only read'), findsOneWidget);
    await tester.tap(_bot, buttons: kPrimaryButton);
    await _settle(tester);
    expect(
      client.calls.toSet().intersection(mobileManagementControls),
      isEmpty,
    );
  });

  _testPage('everything private goes when access is taken back', (
    tester,
  ) async {
    final client = _Client('control');
    final container = await _pump(tester, client, page);
    client.mode = 'disabled';
    await tester.pump(const Duration(seconds: 3));
    await _settle(tester);
    expect(_bot, findsNothing);
    final access = container.read(managementAccessProvider('runtime').notifier);
    await expectLater(access.client.request('sessions'), throwsStateError);
  });

  _testPage('a Host that tells of changes is asked at once and else rarely', (
    tester,
  ) async {
    final client = _Client('control')..tellsOfChanges = true;
    await _pump(tester, client, page);
    client.calls.clear();
    await tester.pump(const Duration(seconds: 30));
    await _settle(tester);
    expect(client.calls, isNot(contains('access')));
    client
      ..mode = 'disabled'
      ..tellOfChange();
    await _settle(tester);
    expect(_bot, findsNothing);

    // One that was missed is found later.
    client.mode = 'control';
    await tester.pump(const Duration(seconds: 45));
    await _settle(tester);
    expect(_bot, findsOneWidget);
  });

  _testPage('a change during a check is not missed', (tester) async {
    final client = _Client('control')..tellsOfChanges = true;
    await _pump(tester, client, page);
    final answer = Completer<void>();
    client
      ..delay = answer.future
      ..tellOfChange();
    await _settle(tester);
    client
      ..mode = 'disabled'
      ..tellOfChange()
      ..delay = null;
    await _settle(tester);
    expect(_bot, findsOneWidget);
    answer.complete();
    await _settle(tester);
    expect(_bot, findsNothing);
  });

  _testPage('a Host that tells of changes is asked again soon after silence', (
    tester,
  ) async {
    final client = _Client('control')..tellsOfChanges = true;
    final container = await _pump(tester, client, page);
    bool connected() =>
        container.read(managementAccessProvider('runtime')).connected;
    client
      ..failure = StateError('The runtime host is busy. Retry the request.')
      ..tellOfChange();
    await _settle(tester);
    expect(connected(), isFalse);
    client.failure = null;
    await tester.pump(const Duration(seconds: 3));
    await _settle(tester);
    expect(connected(), isTrue);
  });

  /// Opens the chat of the Bot with an unsent text and a file.
  Future<ProviderContainer> openPrivate(
    WidgetTester tester,
    _Client client,
  ) async {
    final container = await _pump(tester, client, page);
    await tester.tap(_bot);
    await _settle(tester);
    await tester.enterText(find.byKey(input), 'not sent yet');
    await _settle(tester);
    container
        .read(openChatsProvider('runtime').notifier)
        .openFile(
          const ManagementOpenFile(
            id: 'file',
            name: 'notes.txt',
            view: Text('secret'),
          ),
        );
    await _settle(tester);
    expect(find.text('secret'), findsOneWidget);
    return container;
  }

  void expectKept(ProviderContainer container) {
    expect(_bot, findsOneWidget);
    expect(find.text('secret'), findsOneWidget);
    expect(
      container.read(managementDraftsProvider('runtime')).bots.draft(_home),
      'not sent yet',
    );
  }

  _testPage('a Host that does not answer takes nothing away', (tester) async {
    final client = _Client('control');
    final container = await openPrivate(tester, client);
    final access = container.read(managementAccessProvider('runtime').notifier);
    client.silent = true;
    // The question of this moment and its ten seconds.
    await tester.pump(const Duration(seconds: 3));
    await tester.pump(const Duration(seconds: 10));
    await _settle(tester);
    expectKept(container);
    expect(find.text(mobileManagementSlowMessage), findsOneWidget);
    client.calls.clear();
    await expectLater(access.client.request('prompt'), throwsStateError);
    expect(client.calls, isNot(contains('prompt')));

    client.silent = false;
    await tester.pump(const Duration(seconds: 10));
    await _settle(tester);
    expectKept(container);
    expect(find.text(mobileManagementSlowMessage), findsNothing);
    expect(container.read(managementAccessProvider('runtime')).connected, true);
    container.read(openChatsProvider('runtime').notifier).showChat();
    await _settle(tester);
    expect(find.text('not sent yet'), findsOneWidget);
  });

  _testPage('a busy Host or a lost connection takes nothing away', (
    tester,
  ) async {
    final client = _Client('control');
    final container = await openPrivate(tester, client);
    for (final failure in [
      StateError('The runtime host is busy. Retry the request.'),
      const RuntimeConnectionLost(),
    ]) {
      client.failure = failure;
      await tester.pump(const Duration(seconds: 3));
      await _settle(tester);
      expectKept(container);
    }
    // Whatever ended the connection, nobody refused anything on it.
    client
      ..failure = const FormatException('broken frame')
      ..isConnectionUsable = false;
    await tester.pump(const Duration(seconds: 3));
    await _settle(tester);
    expectKept(container);
  });

  _testPage('a refusal takes everything private away at once', (tester) async {
    final client = _Client('control');
    final container = await openPrivate(tester, client);
    client.failure = StateError(
      'Mobile Management Agent access is not authorized.',
    );
    await tester.pump(const Duration(seconds: 3));
    await _settle(tester);
    expect(_bot, findsNothing);
    expect(find.text('secret'), findsNothing);
    expect(container.read(openChatsProvider('runtime')).files, isEmpty);
    expect(
      container.read(managementDraftsProvider('runtime')).bots.draft(_home),
      isEmpty,
    );
  });

  _testPage('a revoked browser loses everything private', (tester) async {
    final client = _Client('control');
    final container = await openPrivate(tester, client);
    // It is only offline.
    _Connection.latest.fail(
      const AleraCloudException('Offline.', statusCode: 404),
    );
    await _settle(tester);
    expectKept(container);
    _Connection.latest.fail(
      const AleraCloudException('Device revoked.', statusCode: 403),
    );
    await _settle(tester);
    expect(_bot, findsNothing);
    expect(find.text('secret'), findsNothing);
    expect(
      container.read(managementDraftsProvider('runtime')).bots.draft(_home),
      isEmpty,
    );
  });

  _testPage('leaving the page stops asking and keeps drafts', (tester) async {
    final client = _Client('control');
    final container = await _pump(tester, client, page);
    final drafts = container.read(managementDraftsProvider('runtime'));
    _shown.value = false;
    await _settle(tester);
    client.calls.clear();
    await tester.pump(const Duration(seconds: 10));
    expect(client.calls, isEmpty);
    expect(container.read(managementDraftsProvider('runtime')), same(drafts));
  });

  _testPage('the group chat follows the Host', (tester) async {
    final client = _Client('control');
    await _pump(tester, client, chat);
    expect(tester.takeException(), isNull);
    expect(client.calls, contains('rooms'));
    client.calls.clear();
    client.sent.add(.new('roomsChanged', const {'projectId': null}));
    await tester.pump(const Duration(seconds: 1));
    expect(
      client.calls.toSet().intersection({'rooms', 'roomMessages'}),
      isNotEmpty,
    );
  });

  _testPage('the web group chat can add an Agent running elsewhere', (
    tester,
  ) async {
    final client = _Client('control')
      ..room = {
        'unread': 0,
        'features': ['attachments', 'followAgents'],
      }
      ..agents = [
        {
          'tabId': 'web-worker',
          'workspaceId': 'main',
          'workspaceName': 'main',
          'projectId': 'project',
          'projectName': 'Alera',
          'title': 'Running elsewhere',
          'agentType': 'codex',
          'agentName': 'Codex',
          'state': 'working',
          'resumed': false,
          'link': 'none',
        },
      ];
    await _pump(tester, client, chat);
    expect(find.text('Other Running Agents'), findsOneWidget);
    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await _settle(tester);
    final agent = find.byKey(
      const ValueKey('management-room-other-agent-web-worker'),
    );
    expect(agent, findsOneWidget);
    await tester.tap(
      find.descendant(of: agent, matching: find.text('Add to Chat')),
    );
    await _settle(tester);
    expect(client.followedAgents, [
      {'workspaceId': 'main', 'tabId': 'web-worker'},
    ]);
    expect(agent, findsNothing);
    expect(tester.takeException(), isNull);
  });

  _testPage('the group chat page switches to another chat and back', (
    tester,
  ) async {
    final client = _Client('control');
    await _pump(tester, client, chat);
    expect(find.byType(ManagementRoomView), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey(_home)));
    await _settle(tester);
    expect(find.byType(ManagementRoomView), findsNothing);
    expect(find.byKey(input), findsOneWidget);
    await tester.tap(find.byKey(const Key('management-room-entrance')));
    await _settle(tester);
    expect(find.byType(ManagementRoomView), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  _testPage('the group chat asks for no lead when it can only read', (
    tester,
  ) async {
    final client = _Client('readOnly');
    await _pump(tester, client, chat);
    expect(client.calls, contains('rooms'));
    expect(
      client.calls.toSet().intersection(mobileManagementControls),
      isEmpty,
    );
    expect(tester.takeException(), isNull);
  });

  _testPage('a link of a chat opens in a new tab of the browser', (
    tester,
  ) async {
    _openedLinks.clear();
    await _pump(tester, _Client('control'), chat);
    ManagementWebLinks.open(
      tester.element(find.byType(ManagementAgentPanel)),
      'https://alera.test/a',
      Offset.zero,
    );
    expect(_openedLinks, [Uri.parse('https://alera.test/a')]);
  });

  _testPage('the pinned tab counts what waits', (tester) async {
    final client = _Client('control')..room['unread'] = 3;
    await _pump(tester, client, chat);
    expect(_badge('3'), findsOneWidget);
    client.room = {...client.room, 'unread': 0};
    client.sent.add(.new('roomsChanged', const {'projectId': null}));
    await _settle(tester);
    expect(_badge('3'), findsNothing);
  });

  _testPage('files are put into the message by dropping them', (tester) async {
    await _pump(tester, _Client('control'), chat);
    expect(_transfer.isCurrent!(), isTrue);
    // The chat takes the keyboard when it opens.
    expect(_transfer.acceptsPaste!(), isTrue);
    FocusManager.instance.primaryFocus!.unfocus();
    await tester.pump();
    expect(_transfer.acceptsPaste!(), isFalse);
    _transfer.onHover!(true);
    await tester.pump();
    expect(find.byKey(const Key('chat-drop-hint')), findsOneWidget);
    _transfer.onHover!(false);
    await tester.runAsync(() async {
      _transfer.onFiles!([
        _File('notes.txt', [104, 105]),
      ]);
      await Future<void>.delayed(const Duration(milliseconds: 20));
    });
    await _settle(tester);
    expect(find.text('notes.txt'), findsOneWidget);
    // Text is left to the browser, but files are taken while writing.
    await tester.tap(find.byType(TextField).last);
    await _settle(tester);
    expect(_transfer.acceptsPaste!(), isTrue);
  });

  _testPage('a browser that can only read takes no files', (tester) async {
    await _pump(tester, _Client('readOnly'), chat);
    _transfer.onHover?.call(true);
    await tester.pump();
    expect(find.byKey(const Key('chat-drop-hint')), findsNothing);
  });

  _testPage('a path dropped on the message is written as a whole path', (
    tester,
  ) async {
    await _pump(
      tester,
      _Client('control'),
      Row(
        children: [
          const SizedBox(
            width: 100,
            child: PathDraggable(path: 'lib/my file.dart', child: Text('drag')),
          ),
          Expanded(child: chat),
        ],
      ),
    );
    final field = find.byType(TextField).last;
    final mouse = await tester.startGesture(
      tester.getCenter(find.text('drag')),
      kind: PointerDeviceKind.mouse,
    );
    await mouse.moveBy(const Offset(40, 0));
    await tester.pump();
    await mouse.moveTo(tester.getCenter(field));
    await tester.pump();
    expect(find.text('Drop to insert the path'), findsOneWidget);
    await mouse.up();
    await _settle(tester);
    expect(
      tester.widget<TextField>(field).controller!.text,
      r'`C:\work\app\lib\my file.dart` ',
    );
  });

  _testPage('files of messages open beside the chat', (tester) async {
    final client = _Client('control');
    final container = await _pump(tester, client, chat);
    final chats = container.read(openChatsProvider('runtime').notifier);
    for (final name in ['a.txt', 'b.txt']) {
      chats.openFile(
        .new(id: name, name: name, view: Text('content of $name')),
      );
    }
    await _settle(tester);
    expect(find.text('content of b.txt'), findsOneWidget);
    expect(find.byType(ManagementRoomView), findsNothing);
    await tester.tap(
      find.descendant(
        of: find.byKey(const ValueKey('chat-file-b.txt')),
        matching: find.byType(IconButton),
      ),
    );
    await _settle(tester);
    expect(find.text('content of a.txt'), findsOneWidget);
    await tester.tap(find.byKey(const Key('chat-tab')));
    await _settle(tester);
    expect(find.byType(ManagementRoomView), findsOneWidget);
    // They may be private, so they do not outlive the access.
    client.mode = 'disabled';
    await tester.pump(const Duration(seconds: 3));
    await _settle(tester);
    expect(container.read(openChatsProvider('runtime')).files, isEmpty);
    expect(find.text('a.txt'), findsNothing);
  });

  _testPage('the shortcut opens the group chat and leaves it', (tester) async {
    final container = await _pump(tester, _Client('control'), chat);
    final chats = container.read(openChatsProvider('runtime').notifier);
    final view = currentWorkbenchViewProvider;
    chats.open(_home);
    chats.toggleRoom();
    expect(container.read(openChatsProvider('runtime')).chat, OpenChats.roomId);
    expect(container.read(view), WorkbenchView.chats);
    chats.toggleRoom();
    expect(container.read(view), WorkbenchView.workspace);
  });
}
