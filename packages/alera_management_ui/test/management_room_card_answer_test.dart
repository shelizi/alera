import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

const _answer = ValueKey('management-room-card-answer-asked-answer');
final _status = find.textContaining('You answered · ');

Rooms _rooms({String? own, bool working = false}) {
  final rooms = Rooms()
    ..unread = 0
    ..host.memory.selectedRoom = ''
    ..extra = {
      'features': ['recall'],
    };
  rooms.say(
    'Which database?',
    id: 'asked',
    more: {
      'author': 'bot',
      'authorId': bot,
      'authorName': 'Scout',
      'question': {
        'open': false,
        'items': [
          {
            'question': 'Which database?',
            'multiple': false,
            'options': [
              {'label': 'SQLite'},
              {'label': 'Postgres'},
            ],
          },
        ],
        'answers': [
          own == null ? [1] : <int>[],
        ],
        if (own != null) 'own': [own],
        'answeredBy': {'id': 'asked-answer'},
      },
    },
  );
  rooms.say(
    'COMPOSED ANSWER',
    id: 'asked-answer',
    more: {
      'author': 'user',
      'authorName': 'You',
      'replyTo': 'asked',
      'target': {'bot': true, 'id': bot, 'name': 'Scout'},
      if (working) ...{
        'delivery': 'answering',
        'outbound': {'canTakeBack': true, 'canRetry': false},
      },
    },
  );
  return rooms;
}

Finder _inAnswer(Finder what) =>
    find.descendant(of: find.byKey(_answer), matching: what);

void main() {
  for (final phone in [false, true]) {
    Future<void> open(WidgetTester tester, Rooms rooms) async {
      await tester.pumpWidget(
        rooms.panel(phone: phone, expanded: !phone, width: phone ? 390 : 760),
      );
      await settle(tester);
    }

    testWidgets('a chosen answer adds only its time, phone: $phone', (
      tester,
    ) async {
      await open(tester, _rooms());
      expect(_status, findsOne);
      expect(_inAnswer(find.byType(Text)), findsNothing);
      expect(_inAnswer(find.byType(IconButton)), findsNothing);
      expect(tester.getSize(find.byKey(_answer)).height, 0);
      expect(tester.takeException(), isNull);
      await close(tester);
    });

    testWidgets('an answer on its way keeps its state, phone: $phone', (
      tester,
    ) async {
      await open(tester, _rooms(working: true));
      expect(_status, findsOne);
      expect(_inAnswer(find.text('Working')), findsOne);
      expect(_inAnswer(find.text('Take Back')), findsOne);
      expect(_inAnswer(find.text('You')), findsNothing);
      expect(_inAnswer(find.byType(IconButton)), findsNothing);
      expect(
        tester.getCenter(_inAnswer(find.text('Take Back'))).dy,
        closeTo(tester.getCenter(_inAnswer(find.text('Working'))).dy, 4),
      );
      expect(tester.takeException(), isNull);
      await close(tester);
    });

    testWidgets('typed words can be copied and replied to, phone: $phone', (
      tester,
    ) async {
      await open(tester, _rooms(own: 'Keep the local file.'));
      expect(find.text('Keep the local file.'), findsOne);
      expect(find.text('COMPOSED ANSWER'), findsNothing);
      expect(_inAnswer(find.text('You')), findsNothing);
      expect(_inAnswer(find.byIcon(Icons.reply)), findsOne);
      expect(_inAnswer(find.byType(IconButton)), findsNWidgets(2));
      expect(tester.takeException(), isNull);
      await close(tester);
    });
  }
}
