import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_chat_flow_test.dart' hide main;

const bot = 'cccccccc-cccc-4ccc-8ccc-cccccccccccc';
const worker = 'dddddddd-dddd-4ddd-8ddd-dddddddddddd';

/// Two groups, one Bot and one worker that has reported.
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
          {'projectId': 'app', 'botId': bot, 'chatId': id},
        ],
        'assignments': [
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
        ],
      };
    };
    host.answers['postRoomMessage'] = (request) {
      posted.add(request);
      if (refuse) throw StateError('gone');
      say(request['text'] as String, id: request['messageId'] as String);
      return {'message': messages.last};
    };
    host.answers['markRoomRead'] = (request) {
      unread = 0;
      changes.add('app');
      return {'saved': true};
    };
    host.answers['setRoomLead'] = (request) {
      lead = request['botId'] as String?;
      changes.add('app');
      return {'saved': true};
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

  Widget panel({bool expanded = true, bool phone = false}) => MaterialApp(
    home: Scaffold(
      body: SizedBox(
        width: expanded ? 760 : 400,
        height: 560,
        child: ManagementAgentPanel(
          client: host.client,
          memory: host.memory,
          expanded: expanded,
          mobileAccess: phone
              ? const {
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

void main() {
  testWidgets('a mention chooses who gets the message', (tester) async {
    final rooms = Rooms()..report('Build fixed');
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    expect(find.text('2'), findsOneWidget);
    await tester.tap(find.text('APP'));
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
    await tester.tap(find.text('APP'));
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
    rooms.host.memory.selectedRoom = 'app';
    await tester.pumpWidget(rooms.panel(expanded: false, phone: true));
    await settle(tester);
    expect(find.text('Reply'), findsOneWidget);
    expect(find.text('Accept'), findsNothing);
    await close(tester);
  });

  testWidgets('the small panel lists groups and returns to a chat', (
    tester,
  ) async {
    final rooms = Rooms()
      ..say('For the app')
      ..say('For the site', project: 'site');
    await tester.pumpWidget(rooms.panel(expanded: false));
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-session-selector')));
    await settle(tester);
    await tester.tap(find.text('All Groups'));
    await settle(tester);
    expect(find.text('For the app'), findsOneWidget);
    expect(find.text('# SITE'), findsOneWidget);
    expect(input, findsNothing);
    await tester.tap(find.text('# SITE'));
    await settle(tester);
    expect(find.text('For the app'), findsNothing);
    await tester.enterText(input, 'Draft');

    // The panel is closed and opened again.
    await close(tester);
    await tester.pumpWidget(rooms.panel(expanded: false));
    await settle(tester);
    expect(tester.widget<TextField>(input).controller!.text, 'Draft');
    await tester.tap(find.byKey(const Key('management-session-selector')));
    await settle(tester);
    await tester.tap(find.byKey(const ValueKey(id)));
    await settle(tester);
    expect(input, findsNothing);
    expect(rooms.host.memory.selectedRoom, isNull);
    await close(tester);
  });

  testWidgets('older messages load on the way up and stay', (tester) async {
    final rooms = Rooms()..page = 20;
    for (var i = 1; i <= 50; i++) {
      rooms.say('Line $i');
    }
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    await tester.tap(find.text('APP'));
    await settle(tester);
    final list = find.byKey(const ValueKey('management-room-messages-app'));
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

  testWidgets('an older Host shows no groups', (tester) async {
    final rooms = Rooms();
    rooms.host.answers['rooms'] = (_) =>
        throw StateError('Unknown management agent request.');
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    expect(find.text('Groups'), findsNothing);
    await close(tester);
  });
}
