import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_message_links.dart';
import 'package:alera_management_ui/src/management_web_links.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

final peek = find.byKey(const Key('management-room-peek'));
Finder inPeek(Finder what) => find.descendant(of: peek, matching: what);
const _byScout = {'author': 'bot', 'authorId': bot, 'authorName': 'Scout'};

/// Answers for one message, as the Host does, and keeps a question.
class Cited extends Rooms {
  Cited() {
    extra = {'showsRelations': true};
    host.answers['roomRelations'] = (request) {
      looked.add(request['messageId'] as String);
      if (offline) throw StateError('offline');
      final id = request['messageId'];
      if (!messages.any((message) => message['id'] == id)) {
        throw StateError('Message not found.');
      }
      return {'messages': messages, 'assignments': work};
    };
    host.answers['answerRoomQuestion'] = (request) {
      answered.add(request);
      final asked = messages.firstWhere(
        (message) => message['id'] == request['questionId'],
      );
      asked['question'] = {
        ...asked['question']! as Map<String, Object?>,
        'open': false,
        'answers': request['choices'],
      };
      say('SQLite', id: request['messageId'] as String);
      changes.add(null);
      return {'message': messages.last};
    };
  }

  @override
  List<ManagementJson> get work => [
    {...super.work.single, 'reportMessageId': 'message-2'},
  ];
  final looked = <String>[];
  final answered = <ManagementJson>[];
  bool offline = false;

  /// A question and a report far above, and an answer that speaks of both.
  void talk() {
    say(
      'Which database?',
      id: 'asked',
      more: {
        ..._byScout,
        'question': {
          'open': true,
          'answers': null,
          'items': [
            {
              'question': 'Which database?',
              'multiple': false,
              'options': [
                {'label': 'SQLite', 'description': 'One file'},
                {'label': 'Postgres'},
              ],
            },
          ],
        },
      },
    );
    report('The build is green. See [the question](alera-message:asked).');
    for (var i = 0; i < 40; i++) {
      say('Something else $i');
    }
    say(
      'I wait for [the database](alera-message:asked) and '
      '[the build](alera-message:message-2), not [that](alera-message:gone).',
      more: {
        ..._byScout,
        'citations': [
          {
            'messageId': 'asked',
            'state': 'asks',
            'authorName': 'Scout',
            'text': 'Which database?',
          },
          {'messageId': 'message-2', 'state': 'reported'},
          {'messageId': 'gone', 'state': 'gone'},
        ],
      },
    );
    unread = 0;
  }
}

Future<void> _open(
  WidgetTester tester,
  Rooms rooms, {
  bool phone = false,
}) async {
  await tester.pumpWidget(rooms.panel(phone: phone));
  await settle(tester);
  await tester.tap(find.byKey(entrance));
  await settle(tester);
}

Future<void> _tap(WidgetTester tester, String words) async {
  await tester.tapOnText(find.textRange.ofSubstring(words));
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('a question is answered in place', (tester) async {
    for (final phone in [false, true]) {
      final rooms = Cited()
        ..page = 20
        ..talk();
      await _open(tester, rooms, phone: phone);
      final answer = find.textContaining('I wait for', findRichText: true);
      final at = tester.getTopLeft(answer);
      expect(
        find.textContaining(
          'the database (Waiting for Your Answer) and '
          'the build (Not Checked Yet), not that (No Longer There).',
          findRichText: true,
        ),
        findsOneWidget,
      );
      await _tap(tester, 'the database');
      expect(peek, findsOneWidget);
      expect(inPeek(find.text('Scout')), findsOneWidget);
      expect(inPeek(find.text('Waiting for Your Answer')), findsOneWidget);
      // The chat stays where it is.
      expect(tester.getTopLeft(answer), at);
      await tester.tap(inPeek(find.text('SQLite')));
      await tester.pumpAndSettle();
      await tester.tap(inPeek(find.text('Send Answer')));
      await tester.pumpAndSettle();
      expect(rooms.answered.single['questionId'], 'asked');
      expect(rooms.answered.single['choices'], [
        [0],
      ]);
      expect(peek, findsOneWidget);
      expect(inPeek(find.text('Waiting for Your Answer')), findsNothing);
      expect(inPeek(find.text('Send Answer')), findsNothing);
      await tester.tap(inPeek(find.byTooltip('Close')));
      await tester.pumpAndSettle();
      expect(peek, findsNothing);
      await close(tester);
    }
  });

  testWidgets('a result is accepted in place, and leads on', (tester) async {
    final rooms = Cited()
      ..page = 20
      ..talk();
    await _open(tester, rooms);
    await _tap(tester, 'the build');
    expect(inPeek(find.text('Not Marked as Done')), findsWidgets);
    await tester.tap(inPeek(find.text('Mark as Done')));
    await tester.pumpAndSettle();
    expect(rooms.state, 'accepted');
    expect(inPeek(find.text('Mark as Done')), findsNothing);

    // Its own link shows in the same place, with a way back.
    await _tap(tester, 'the question');
    expect(peek, findsOneWidget);
    expect(inPeek(find.text('Send Answer')), findsOneWidget);
    await tester.tap(inPeek(find.byTooltip('Back to the Previous Message')));
    await tester.pumpAndSettle();
    expect(inPeek(find.text('Send Answer')), findsNothing);

    await tester.tap(find.byKey(const Key('management-peek-jump')));
    await tester.pumpAndSettle();
    expect(peek, findsNothing);
    expect(
      find
          .textContaining('The build is green', findRichText: true)
          .hitTestable(),
      findsOneWidget,
    );
    await tester.pump(const Duration(seconds: 3));
    await close(tester);
  });

  testWidgets('the lead is asked for a check in place', (tester) async {
    final rooms = Cited()
      ..owner = bot
      ..leadCheck = 'open'
      ..talk();
    await _open(tester, rooms);
    await _tap(tester, 'the build');
    expect(inPeek(find.text('Not Checked Yet')), findsWidgets);
    await tester.tap(inPeek(find.text('Ask the Lead to Check')));
    await tester.pumpAndSettle();
    expect(rooms.leadAsked, [
      {'assignmentId': worker},
    ]);
    expect(rooms.state, 'reported');
    expect(inPeek(find.text('Ask the Lead to Check')), findsNothing);
    expect(inPeek(find.text('Waiting for the Lead to Check')), findsWidgets);
    await close(tester);
  });

  testWidgets('web pages open from a message above the chat too', (
    tester,
  ) async {
    final rooms = Cited()..say('Read https://alera.test/a。', id: 'message-0');
    rooms
      ..say('See [the page](alera-message:message-0).', more: _byScout)
      ..unread = 0;
    final app = rooms.panel() as MaterialApp;
    final opened = <String>[];
    // Below the Navigator, as in the apps, so a dialog is not inside of it.
    await tester.pumpWidget(
      MaterialApp(
        home: ManagementWebLinks(
          onOpen: (address, _) => opened.add(address),
          child: app.home!,
        ),
      ),
    );
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    // An own message.
    await _tap(tester, 'https://alera.test/a');
    expect(opened, ['https://alera.test/a']);
    await _tap(tester, 'the page');
    await tester.tapOnText(
      find.textRange.ofSubstring('https://alera.test/a', descendentOf: peek),
    );
    expect(opened, hasLength(2));
    await close(tester);
  });

  testWidgets('work of the lead has no button there', (tester) async {
    final rooms = Cited()
      ..owner = bot
      ..talk();
    await _open(tester, rooms);
    await _tap(tester, 'the build');
    expect(inPeek(find.text('Waiting for the Lead to Check')), findsWidgets);
    expect(inPeek(find.text('Mark as Done')), findsNothing);
    // What is wrong with it is told to the lead.
    await tester.tap(find.byKey(const Key('management-peek-reply')));
    await tester.pumpAndSettle();
    expect(peek, findsNothing);
    expect(find.text('To: Scout'), findsOneWidget);
    await close(tester);
  });

  testWidgets(
    'a message that is gone says so, one offline can be tried again',
    (tester) async {
      final rooms = Cited()
        ..page = 20
        ..talk();
      await _open(tester, rooms);
      await _tap(tester, 'that');
      expect(find.textContaining('no longer exists'), findsOneWidget);
      expect(find.byKey(const Key('management-peek-jump')), findsNothing);
      await tester.tap(inPeek(find.byTooltip('Close')));
      await tester.pumpAndSettle();

      rooms.offline = true;
      await _tap(tester, 'the database');
      expect(find.textContaining('could not be loaded'), findsOneWidget);
      rooms.offline = false;
      await tester.tap(find.text('Try Again'));
      await tester.pumpAndSettle();
      expect(inPeek(find.text('Send Answer')), findsOneWidget);
      await close(tester);
    },
  );

  testWidgets('who may only read cannot answer', (tester) async {
    final rooms = Cited()..talk();
    await tester.pumpWidget(rooms.panel(readOnly: true));
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    await _tap(tester, 'the database');
    expect(peek, findsOneWidget);
    expect(inPeek(find.text('Send Answer')), findsNothing);
    await tester.tap(inPeek(find.byTooltip('Close')));
    await tester.pumpAndSettle();
    await _tap(tester, 'the build');
    expect(inPeek(find.text('Mark as Done')), findsNothing);
    await close(tester);
  });

  testWidgets('a chat of a Bot shows it without leaving', (tester) async {
    final rooms = Cited()..talk();
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    ManagementMessageLinks.open(
      tester.element(
        find
            .descendant(
              of: find.byType(ManagementMessageLinks),
              matching: find.byType(Column),
            )
            .first,
      ),
      'asked',
    );
    await tester.pumpAndSettle();
    expect(inPeek(find.text('SQLite')), findsOneWidget);
    expect(find.byKey(entrance), findsOneWidget);
    await tester.tap(find.byKey(const Key('management-peek-jump')));
    await tester.pumpAndSettle();
    expect(peek, findsNothing);
    expect(find.text('Send Answer').hitTestable(), findsOneWidget);
    await tester.pump(const Duration(seconds: 3));
    await close(tester);
  });
}
