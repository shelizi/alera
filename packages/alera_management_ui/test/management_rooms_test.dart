import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_chat_flow_test.dart' hide main;

const bot = 'cccccccc-cccc-4ccc-8ccc-cccccccccccc';
const worker = 'dddddddd-dddd-4ddd-8ddd-dddddddddddd';

/// Two projects, one Bot and one worker that has reported.
class Rooms {
  Rooms() {
    host.answers['bots'] = (_) => {
      'revision': 1,
      'bots': [
        {
          'id': bot,
          'name': 'Scout',
          'purpose': '',
          'avatar': 'robot',
          'pinned': false,
          'archived': false,
          'sessionIds': <Object?>[],
        },
      ],
      'schedules': <Object?>[],
    };
    host.answers['rooms'] = (_) => {
      'rooms': [
        for (final project in ['app', 'site'])
          {
            'projectId': project,
            'name': project.toUpperCase(),
            'leadBotId': project == 'app' ? lead : null,
            'unread': project == 'app' ? unread : 0,
            'readSequence': 0,
            'lastMessage': null,
          },
      ],
      if (!old)
        'room': {
          'leadBotId': lead,
          if (settings) 'lead': leadSettings,
          'unread': unread,
          'readSequence': 0,
          'workers': work,
          'start': ?start,
        },
    };
    host.answers['roomMessages'] = (request) {
      final before = request['beforeSequence'] as int?;
      final all = [
        for (final message in messages)
          if ((request['projectId'] == null ||
                  message['projectId'] == request['projectId']) &&
              (before == null || (message['sequence'] as int) < before))
            message,
      ];
      return {
        'messages': all.length > page ? all.sublist(all.length - page) : all,
        'hasMore': all.length > page,
        'chats': [
          {'projectId': request['projectId'] ?? '', 'botId': bot, 'chatId': id},
        ],
        'assignments': work,
      };
    };
    host.answers['postRoomMessage'] = (request) {
      posted.add(request);
      if (refuse) throw StateError('gone');
      say(
        request['text'] as String,
        id: request['messageId'] as String,
        project: request['projectId'] as String,
      );
      return {'message': messages.last};
    };
    host.answers['startRoomWorker'] = (request) {
      started.add(request);
      if (refuse) throw StateError('busy');
      say(
        request['text'] as String,
        id: request['messageId'] as String,
        project: request['projectId'] as String,
      );
      return {'message': messages.last};
    };
    host.answers['sendRoomMessageNow'] = (request) {
      interrupted.add(request);
      return {'message': messages.last};
    };
    host.answers['markRoomRead'] = (request) {
      unread = 0;
      changes.add('app');
      return {'saved': true};
    };
    host.answers['saveRoomLead'] = (request) {
      saved.add(request);
      if (refuse) throw StateError('answering');
      leadSettings = {
        'id': bot,
        'archived': false,
        ...request,
        'chatId': id,
        'models': {'claude': 'opus'},
        if (choosesModel) 'choosesModel': true,
      };
      changes.add(null);
      return leadSettings!;
    };
    host.answers['roomLeadOptions'] = (request) {
      asked.add(request);
      if (refuseOptions) throw StateError('no adapter');
      final provider = request['provider'] ?? leadSettings?['provider'];
      if (request['load'] == true) loading = true;
      return leadOptions(provider as String);
    };
    host.answers['setRoomLeadOption'] = (request) {
      chosen.add(request);
      if (refuse) throw StateError('answering');
      final provider = leadSettings!['provider'] as String;
      for (final option in options[provider]!) {
        if (option['id'] == request['configId']) {
          option['currentValue'] = request['value'];
        }
      }
      if (request['configId'] == 'model') {
        leadSettings = {...leadSettings!, 'modelName': 'Haiku'};
      }
      return leadOptions(provider);
    };
    host.answers['acceptAssignment'] = (_) {
      state = 'accepted';
      changes.add(null);
      return {'botId': bot, 'assignments': <Object?>[]};
    };
  }

  final host = Host();
  final changes = StreamController<String?>.broadcast();
  final messages = <ManagementJson>[];
  final posted = <ManagementJson>[];
  final started = <ManagementJson>[];
  final interrupted = <ManagementJson>[];

  List<ManagementJson> get work => [
    {
      'id': worker,
      'title': 'Fix the build',
      'state': state,
      'projectId': 'app',
      'workspaceId': 'main',
      'workspaceName': 'main',
      'profileName': 'Codex',
      'tabId': 'tab',
      'canBeTold': true,
    },
  ];

  /// A Host from when each project had its own group.
  bool old = false;

  /// False for a Host that only names its lead.
  bool settings = true;
  ManagementJson? leadSettings;
  final saved = <ManagementJson>[];

  /// False for a Host where only the chat of the lead changes its model.
  bool choosesModel = true;
  bool refuseOptions = false;
  bool loading = false;
  final asked = <ManagementJson>[];
  final chosen = <ManagementJson>[];

  /// What each Agent has reported.
  final options = <String, List<ManagementJson>>{};

  ManagementJson leadOptions(String provider) {
    final current = provider == leadSettings?['provider'];
    final known = options[provider] ?? const [];
    return {
      'provider': provider,
      'current': current,
      'phase': current ? (loading ? 'starting' : 'stopped') : null,
      'loading': current && loading && known.isEmpty,
      'changePending': false,
      'configOptions': known,
    };
  }

  /// What can start.
  ManagementJson? start;
  int page = 60;
  int unread = 2;
  String state = 'reported';
  String? lead;
  bool refuse = false;

  void say(
    String text, {
    String? id,
    String project = 'app',
    ManagementJson more = const {'author': 'user', 'authorName': 'You'},
  }) => messages.add({
    'sequence': messages.length + 1,
    'id': id ?? 'message-${messages.length + 1}',
    'projectId': project,
    'text': text,
    'createdAt': '2026-12-25T10:00:00Z',
    ...more,
  });

  void report(String text) => say(
    text,
    more: {
      'author': 'worker',
      'authorId': worker,
      'authorName': 'Codex',
      'event': 'reported',
      'assignmentId': worker,
    },
  );

  Widget panel({
    bool expanded = true,
    bool phone = false,
    List<String> providers = const [],
  }) => MaterialApp(
    home: Scaffold(
      body: SizedBox(
        width: expanded ? 760 : 400,
        height: 560,
        child: ManagementAgentPanel(
          client: host.client,
          memory: host.memory,
          expanded: expanded,
          mobileAccess: phone
              ? {
                  'providers': providers,
                  'enabled': true,
                  'mode': 'control',
                  'canControl': true,
                  'canReview': false,
                }
              : null,
          onClose: () {},
          platform: ManagementChatPlatform(roomChanges: changes.stream),
        ),
      ),
    ),
  );
}

Future<void> settle(WidgetTester tester) async {
  for (var i = 0; i < 8; i++) {
    await tester.pump(const Duration(milliseconds: 20));
  }
}

Future<void> close(WidgetTester tester) async {
  await tester.pumpWidget(const SizedBox.shrink());
  await tester.pump();
}

final input = find.byKey(const Key('management-room-input'));
const entrance = Key('management-room-entrance');

Future<void> show(WidgetTester tester, String project) async {
  await tester.tap(find.byKey(const Key('management-room-project')));
  await tester.pumpAndSettle();
  await tester.tap(find.text(project).last);
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('a mention chooses who gets the message', (tester) async {
    final rooms = Rooms()..report('Build fixed');
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    expect(find.text('2'), findsOneWidget);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    expect(find.text('Build fixed'), findsOneWidget);
    expect(find.text('Note: nobody is asked to act'), findsOneWidget);
    // What was on screen counts as read.
    expect(rooms.unread, 0);

    await tester.enterText(input, 'Ship it @sc');
    await settle(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(rooms.posted, isEmpty);
    expect(find.text('To: Scout'), findsOneWidget);
    rooms.refuse = true;
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(find.textContaining('could not be sent'), findsOneWidget);
    rooms.refuse = false;
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(rooms.posted, hasLength(2));
    // The same message, so the Host stores it once.
    expect(rooms.posted[0], rooms.posted[1]);
    expect(rooms.posted[1]['text'], 'Ship it');
    expect(rooms.posted[1]['target'], {'kind': 'bot', 'id': bot});
    expect(tester.widget<TextField>(input).controller!.text, isEmpty);
    await close(tester);
  });

  testWidgets('only the last entry of a worker offers actions', (tester) async {
    final rooms = Rooms()
      ..report('First try')
      ..report('Second try');
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    expect(find.text('Accept'), findsOneWidget);
    await tester.tap(find.text('Reply'));
    await tester.pump();
    expect(find.text('To: Codex'), findsOneWidget);
    await tester.enterText(input, 'Add a test');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(rooms.posted.single['target'], {'kind': 'assignment', 'id': worker});
    expect(rooms.posted.single['replyTo'], 'message-2');
    await tester.tap(find.text('Accept'));
    await settle(tester);
    expect(find.text('Accept'), findsNothing);
    await close(tester);
  });

  testWidgets('a phone answers workers but does not decide about them', (
    tester,
  ) async {
    final rooms = Rooms()..report('**Fixed**');
    rooms.host.memory.selectedRoom = '';
    await tester.pumpWidget(rooms.panel(expanded: false, phone: true));
    await settle(tester);
    expect(find.text('Reply'), findsOneWidget);
    expect(find.text('Accept'), findsNothing);
    await close(tester);
  });

  testWidgets('a project only filters what is shown', (tester) async {
    final rooms = Rooms()
      ..say('For the app')
      ..say('For the site', project: 'site')
      ..say('For nobody', project: '');
    await tester.pumpWidget(rooms.panel(expanded: false));
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-session-selector')));
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    expect(find.text('For the app'), findsOneWidget);
    expect(find.text('For nobody'), findsOneWidget);
    expect(find.text('# SITE'), findsOneWidget);
    await tester.enterText(input, 'Go on @cod');
    await settle(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    await show(tester, 'SITE');
    expect(find.text('For the app'), findsNothing);
    expect(find.text('For the site'), findsOneWidget);
    // What was being written stays, and so does everyone it can go to.
    expect(tester.widget<TextField>(input).controller!.text, 'Go on ');
    expect(find.text('To: Codex'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(rooms.posted.single['projectId'], 'app');
    await tester.enterText(input, 'A note');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(rooms.posted.last['projectId'], 'site');
    await show(tester, 'All Projects');
    expect(find.text('Go on'), findsOneWidget);
    await tester.tap(find.text('# SITE').hitTestable().first);
    await settle(tester);
    expect(find.text('Go on'), findsNothing);
    await tester.enterText(input, 'Draft');

    // The panel is closed and opened again.
    await close(tester);
    await tester.pumpWidget(rooms.panel(expanded: false));
    await settle(tester);
    expect(tester.widget<TextField>(input).controller!.text, 'Draft');
    expect(find.text('Go on'), findsNothing);
    await tester.tap(find.byKey(const Key('management-session-selector')));
    await settle(tester);
    await tester.tap(find.byKey(const ValueKey(id)));
    await settle(tester);
    expect(input, findsNothing);
    expect(rooms.host.memory.selectedRoom, isNull);
    await close(tester);
  });

  testWidgets('a # says which project a message is about', (tester) async {
    final rooms = Rooms()
      ..start = {
        'agents': [
          {'id': 'claude', 'name': 'Claude', 'agentType': 'claude'},
        ],
        'workspaces': [
          for (final (id, project) in [('main', 'app'), ('docs', 'site')])
            {'id': id, 'name': id, 'projectId': project, 'busy': false},
        ],
      };
    const about = Key('management-room-about');
    Future<void> write(String text) async {
      await tester.enterText(input, text);
      await settle(tester);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await settle(tester);
    }

    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    expect(find.byKey(about), findsNothing);
    await write('Look at this #si');
    expect(rooms.posted, isEmpty);
    expect(tester.widget<TextField>(input).controller!.text, 'Look at this ');
    expect(tester.widget<Text>(find.byKey(about)).data, '# SITE');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(rooms.posted.single['projectId'], 'site');
    expect(find.byKey(about), findsNothing);

    // The wide sign works too, and the project stays when a Bot is chosen.
    await write('＃app');
    await write('Go @sco');
    expect(find.text('To: Scout'), findsOneWidget);
    expect(tester.widget<Text>(find.byKey(about)).data, '# APP');
    await tester.tap(find.byKey(about));
    await settle(tester);
    expect(find.byKey(about), findsNothing);
    expect(find.text('To: Scout'), findsOneWidget);

    // It decides where a new Agent starts, before or after the Agent.
    await write('Write @cla');
    expect(find.text('Choose a Worktree'), findsOneWidget);
    await write('Write #site');
    expect(find.text('SITE / docs'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(rooms.started.single['projectId'], 'site');
    expect(rooms.started.single['workspaceId'], 'docs');

    // A worker stays in the project of its work.
    await write('#site');
    await write('Go on @cod');
    expect(tester.widget<Text>(find.byKey(about)).data, '# APP');
    await write('Go on #site');
    expect(rooms.posted.last['projectId'], 'app');
    expect(rooms.posted.last['text'], 'Go on #site');

    // Neither a heading nor a number is a project.
    await write('# Plan');
    await write('Fix #12');
    expect([for (final sent in rooms.posted) sent['text']].sublist(2), [
      '# Plan',
      'Fix #12',
    ]);
    await close(tester);
  });

  testWidgets('an answer quotes a report that is not loaded', (tester) async {
    final rooms = Rooms()
      ..say(
        'I checked it.',
        more: {
          'author': 'bot',
          'authorId': bot,
          'authorName': 'Scout',
          'replyTo': 'gone',
          'quote': {'authorName': 'Codex', 'text': 'Build fixed'},
        },
      );
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    expect(find.text('Codex: Build fixed'), findsOneWidget);
    await close(tester);
  });

  testWidgets('an older Host needs a project for a message', (tester) async {
    final rooms = Rooms()..old = true;
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    await tester.enterText(input, 'Hello');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(rooms.posted, isEmpty);
    expect(find.textContaining('Choose a project first'), findsOneWidget);
    await show(tester, 'APP');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(rooms.posted.single['projectId'], 'app');
    await close(tester);
  });

  testWidgets('older messages load on the way up and stay', (tester) async {
    final rooms = Rooms()..page = 20;
    for (var i = 1; i <= 50; i++) {
      rooms.say('Line $i');
    }
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    final list = find.byKey(const ValueKey('management-room-messages-'));
    for (var i = 0; i < 12; i++) {
      await tester.drag(list, const Offset(0, 400));
      await settle(tester);
    }
    expect(find.textContaining('Line 1', findRichText: true), findsWidgets);
    rooms.say('Newest');
    rooms.changes.add('app');
    await settle(tester);
    for (var i = 0; i < 14; i++) {
      await tester.drag(list, const Offset(0, -400));
      await settle(tester);
    }
    expect(find.text('Newest'), findsOneWidget);
    await close(tester);
  });

  testWidgets('a new Agent starts only in a chosen free worktree', (
    tester,
  ) async {
    final rooms = Rooms()
      ..start = {
        'agents': [
          {'id': 'claude', 'name': 'Claude', 'agentType': 'claude'},
        ],
        'workspaces': [
          for (final (name, project) in [
            ('main', 'app'),
            ('fix', 'app'),
            ('docs', 'site'),
          ])
            {
              'id': name,
              'name': name,
              'projectId': project,
              'busy': name == 'main',
            },
        ],
      };
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    await tester.enterText(input, 'Write the guide @cla');
    await settle(tester);
    expect(find.text('Start a New Agent'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(find.text('New: Claude'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(rooms.started, isEmpty);

    await tester.tap(find.byKey(const Key('management-room-start-in')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('APP / main').last);
    await tester.pumpAndSettle();
    await tester.tap(find.text('SITE / docs').last);
    await tester.pumpAndSettle();
    rooms.refuse = true;
    final send = find.byKey(const Key('management-room-send'));
    await tester.tap(send);
    await settle(tester);
    expect(find.textContaining('could not start'), findsOneWidget);
    rooms.refuse = false;
    await tester.tap(send);
    await settle(tester);
    expect(rooms.started, hasLength(2));
    // The same request, so the Host starts one Agent.
    expect(rooms.started[0], rooms.started[1]);
    expect(rooms.started[1]['workspaceId'], 'docs');
    expect(rooms.started[1]['projectId'], 'site');
    expect(rooms.started[1]['profileId'], 'claude');
    expect(rooms.started[1]['text'], 'Write the guide');
    expect(rooms.posted, isEmpty);
    expect(find.text('New: Claude'), findsNothing);
    await close(tester);
  });

  testWidgets('a waiting message can go to a busy worker now', (tester) async {
    final rooms = Rooms();
    for (final kind in ['bot', 'assignment']) {
      rooms.say(
        'For a $kind',
        more: {
          'author': 'user',
          'authorName': 'You',
          'delivery': 'queued',
          'target': {
            'kind': kind,
            'id': kind == 'bot' ? bot : worker,
            'name': 'Someone',
          },
        },
      );
    }
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    expect(find.text('Cancel'), findsNWidgets(2));
    await tester.tap(find.text('Send Now'));
    await settle(tester);
    expect(rooms.interrupted, [
      {'messageId': 'message-2'},
    ]);
    await close(tester);
  });

  const leadButton = Key('management-room-lead');
  const nameField = Key('management-lead-name');
  const instructionsField = Key('management-lead-instructions');
  const saveButton = Key('management-lead-save');
  String textOf(WidgetTester tester, Key key) =>
      tester.widget<TextField>(find.byKey(key)).controller!.text;
  Future<void> openRoom(WidgetTester tester, Rooms rooms) async {
    rooms.host.memory.selectedRoom = '';
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
  }

  Future<void> tapSeen(WidgetTester tester, Finder finder) async {
    // Typing scrolls to the caret first.
    await tester.pumpAndSettle();
    await tester.ensureVisible(finder);
    await tester.pumpAndSettle();
    await tester.tap(finder);
    await tester.pumpAndSettle();
  }

  testWidgets('a lead is set up with a recommended Agent', (tester) async {
    final rooms = Rooms();
    await openRoom(tester, rooms);
    await tester.tap(find.text('Set Up Lead'));
    await tester.pumpAndSettle();
    expect(textOf(tester, nameField), 'Lead');
    expect(
      textOf(tester, instructionsField),
      startsWith('Answer short questions yourself.'),
    );
    await tapSeen(tester, find.byKey(const Key('management-lead-agent')));
    expect(find.text('Recommended'), findsOneWidget);
    expect(find.text('Not Fully Tested'), findsOneWidget);
    await tester.tap(
      find.byKey(const ValueKey('management-lead-agent-claude')),
    );
    await tester.pumpAndSettle();
    expect(find.text('Open Lead Chat'), findsNothing);
    await tester.enterText(find.byKey(nameField), ' ');
    await tester.pump();
    expect(
      tester.widget<FilledButton>(find.byKey(saveButton)).onPressed,
      isNull,
    );
    await tester.enterText(find.byKey(nameField), 'Captain');
    await tapSeen(tester, find.byKey(const Key('management-lead-asks')));
    await tester.tap(find.byKey(saveButton));
    await tester.pumpAndSettle();
    expect(rooms.saved.single, {
      'name': 'Captain',
      'instructions': startsWith('Answer short questions yourself.'),
      'provider': 'claude',
      'asksFirst': true,
    });
    expect(find.text('Lead Settings'), findsNothing);
    expect(find.text('Lead: Captain'), findsOneWidget);
    expect(find.text('To: Captain'), findsOneWidget);
    await close(tester);
  });

  testWidgets('a refused change keeps what was entered', (tester) async {
    final rooms = Rooms()
      ..leadSettings = {
        'id': bot,
        'name': 'Scout',
        'instructions': 'Be brief.',
        'provider': 'claude',
        'asksFirst': false,
        'archived': false,
        'chatId': id,
        'models': {'devin': 'swe'},
      };
    await openRoom(tester, rooms);
    await tester.tap(find.byKey(leadButton));
    await tester.pumpAndSettle();
    expect(textOf(tester, instructionsField), 'Be brief.');
    await tester.enterText(find.byKey(instructionsField), 'Plan first.');
    await tapSeen(tester, find.byKey(const Key('management-lead-agent')));
    expect(find.text('Not Fully Tested · Last model: swe'), findsOneWidget);

    // Another app changes the lead meanwhile.
    rooms.leadSettings = {
      ...rooms.leadSettings!,
      'instructions': 'Other text',
      'models': {'devin': 'swe-2'},
    };
    rooms.changes.add(null);
    await settle(tester);
    expect(find.textContaining('Last model: swe-2'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('management-lead-agent-devin')));
    await tester.pumpAndSettle();
    expect(textOf(tester, instructionsField), 'Plan first.');

    rooms.refuse = true;
    await tester.tap(find.byKey(saveButton));
    await tester.pumpAndSettle();
    expect(
      find.textContaining('The lead could not be changed.'),
      findsOneWidget,
    );
    expect(textOf(tester, instructionsField), 'Plan first.');
    rooms.refuse = false;
    await tester.tap(find.byKey(saveButton));
    await tester.pumpAndSettle();
    expect(find.text('Lead Settings'), findsNothing);
    expect(rooms.saved, hasLength(2));
    expect(rooms.saved.last['provider'], 'devin');
    expect(rooms.saved.last['instructions'], 'Plan first.');

    await tester.tap(find.byKey(leadButton));
    await tester.pumpAndSettle();
    await tapSeen(tester, find.text('Restore Default'));
    expect(
      textOf(tester, instructionsField),
      startsWith('Answer short questions yourself.'),
    );
    await tapSeen(tester, find.text('Open Lead Chat'));
    expect(find.text('Lead Settings'), findsNothing);
    expect(input, findsNothing);
    expect(rooms.host.memory.selectedId, id);
    await close(tester);
  });

  testWidgets('an archived lead can be set up again on a phone', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(360, 640);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final rooms = Rooms()
      ..leadSettings = {
        'id': bot,
        'name': 'Scout',
        'instructions': 'Be brief.',
        'provider': 'codex',
        'asksFirst': true,
        'archived': true,
      };
    rooms.host.memory.selectedRoom = '';
    await tester.pumpWidget(
      rooms.panel(expanded: false, phone: true, providers: ['devin', 'claude']),
    );
    await settle(tester);
    expect(find.text('Note: nobody is asked to act'), findsOneWidget);
    await tester.tap(find.text('Set Up Lead'));
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(textOf(tester, nameField), 'Scout');
    // This lead is from a Host that cannot choose its model here.
    expect(find.byKey(const Key('management-lead-model')), findsNothing);
    await tapSeen(tester, find.byKey(const Key('management-lead-agent')));
    for (final agent in ['claude', 'devin', 'codex']) {
      expect(
        find.byKey(ValueKey('management-lead-agent-$agent')),
        findsOneWidget,
      );
    }
    await tester.tap(find.byKey(const ValueKey('management-lead-agent-codex')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(saveButton));
    await tester.pumpAndSettle();
    expect(rooms.saved.single['provider'], 'codex');
    expect(find.text('Lead: Scout'), findsOneWidget);
    await close(tester);
  });

  testWidgets('an older Host only names its lead', (tester) async {
    final rooms = Rooms()
      ..settings = false
      ..lead = bot;
    await openRoom(tester, rooms);
    expect(find.text('Lead: Scout'), findsOneWidget);
    expect(find.text('To: Scout'), findsOneWidget);
    await tester.tap(find.byKey(leadButton));
    await tester.pumpAndSettle();
    expect(find.text('Lead Settings'), findsNothing);
    await close(tester);
  });

  testWidgets('a question is answered with its choices', (tester) async {
    final rooms = Rooms();
    final question = <String, Object?>{
      'open': true,
      'answers': null,
      'items': [
        {
          'question': 'Which database?',
          'multiple': false,
          'options': [
            {'label': 'SQLite', 'description': 'One file'},
            {'label': 'Postgres', 'description': ''},
          ],
        },
        {
          'question': 'Which tests?',
          'multiple': true,
          'options': [
            {'label': 'Unit', 'description': ''},
            {'label': 'Window', 'description': ''},
          ],
        },
      ],
    };
    rooms.say(
      'As text',
      id: 'ask',
      more: {
        'author': 'bot',
        'authorId': bot,
        'authorName': 'Scout',
        'question': question,
      },
    );
    final answers = <ManagementJson>[];
    rooms.host.answers['answerRoomQuestion'] = (request) {
      answers.add(request);
      if (rooms.refuse) throw StateError('closed');
      question['open'] = false;
      question['answers'] = request['choices'];
      return {'message': rooms.messages.last};
    };
    await openRoom(tester, rooms);
    expect(find.text('As text'), findsNothing);
    expect(find.text('One file'), findsOneWidget);
    Finder option(int question, int option) =>
        find.byKey(ValueKey('management-room-choice-$question-$option'));
    final send = find.byKey(const Key('management-room-answer'));
    await tester.tap(option(0, 0));
    await tester.tap(option(0, 1));
    await tester.pump();
    await tester.tap(send);
    await settle(tester);
    expect(answers, isEmpty);
    await tester.tap(option(1, 1));
    await tester.tap(option(1, 0));
    await tester.pump();
    rooms.refuse = true;
    await tester.tap(send);
    await settle(tester);
    expect(
      find.text('The answer could not be sent. The question may be closed.'),
      findsOneWidget,
    );
    rooms.refuse = false;
    await tester.tap(send);
    rooms.changes.add('app');
    await settle(tester);
    expect(answers.last['questionId'], 'ask');
    expect(answers.last['choices'], [
      [1],
      [0, 1],
    ]);
    expect(send, findsNothing);
    expect(find.byIcon(Icons.radio_button_checked), findsOneWidget);
    expect(find.byIcon(Icons.check_box), findsNWidgets(2));
    await close(tester);
  });

  testWidgets('what a Bot tells a worker names the worker', (tester) async {
    final rooms = Rooms()
      ..say(
        'Add a test',
        more: {
          'author': 'bot',
          'authorId': bot,
          'authorName': 'Scout',
          'target': {'kind': 'assignment', 'id': worker, 'name': 'Codex'},
          'delivery': 'queued',
        },
      );
    await openRoom(tester, rooms);
    expect(find.text('To: Codex · Queued'), findsOneWidget);
    await close(tester);
  });

  testWidgets('a Host without a group chat shows no entrance', (tester) async {
    final rooms = Rooms();
    rooms.host.answers['rooms'] = (_) =>
        throw StateError('Unknown management agent request.');
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    expect(find.byKey(entrance), findsNothing);
    await close(tester);
  });
}
