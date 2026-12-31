import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

/// A Bot that asks two questions, of which the second takes several choices.
class AskingRooms extends Rooms {
  AskingRooms({bool own = true, String first = 'Which database?'}) {
    unread = 0;
    extra = {
      'features': [if (own) 'ownAnswers'],
    };
    question = {
      'open': true,
      'answers': null,
      'items': [
        {
          'question': first,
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
    say(
      'The text of the question',
      id: 'ask',
      more: {
        'author': 'bot',
        'authorId': bot,
        'authorName': 'Scout',
        'question': question,
      },
    );
    host.memory.selectedRoom = '';
    host.answers['answerRoomQuestion'] = (request) {
      sent.add(request);
      if (refuse) throw StateError('closed');
      question['open'] = false;
      question['answers'] = request['choices'];
      question['own'] = request['own'];
      return {'message': messages.last};
    };
  }
  late final Map<String, Object?> question;
  final sent = <ManagementJson>[];
}

Finder option(int question, int at) =>
    find.byKey(ValueKey('management-room-choice-$question-$at'));
Finder other(int question) =>
    find.byKey(ValueKey('management-room-other-$question'));
Finder field(int question) =>
    find.byKey(ValueKey('management-room-own-$question'));
Finder tab(int page) =>
    find.byKey(ValueKey('management-room-question-tab-$page'));
final next = find.byKey(const Key('management-room-next-question'));
final send = find.byKey(const Key('management-room-answer'));

void main() {
  Future<void> tap(WidgetTester tester, Finder what) async {
    await tester.ensureVisible(what);
    await tester.pump();
    await tester.tap(what);
    // A field that gets the keyboard scrolls into view.
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
  }

  for (final phone in [false, true]) {
    testWidgets('a question is answered in own words, phone $phone', (
      tester,
    ) async {
      final rooms = AskingRooms();
      Future<void> show() async {
        await tester.pumpWidget(rooms.panel(expanded: !phone, phone: phone));
        await settle(tester);
      }

      await show();
      await tap(tester, option(0, 0));
      expect(field(0), findsNothing);
      await tap(tester, other(0));
      // Nothing is written yet, so it cannot go on and says why.
      expect(find.text('Write your answer to go on.'), findsOneWidget);
      final writing = find.descendant(
        of: field(0),
        matching: find.byType(EditableText),
      );
      expect(
        tester.widget<EditableText>(writing).focusNode.hasFocus,
        isTrue,
        reason: 'the user can write at once',
      );
      await tap(tester, next);
      expect(field(0), findsOneWidget);
      await tester.enterText(field(0), '  DuckDB ');
      await tester.pump();
      expect(find.text('Write your answer to go on.'), findsNothing);

      // A single choice and own words can be sent together. The words stay
      // selected when the choice changes.
      await tap(tester, option(0, 1));
      expect(field(0), findsOneWidget);
      expect(find.text('  DuckDB '), findsOneWidget);
      await tap(tester, next);

      // With several choices both can be given.
      await tap(tester, option(1, 0));
      await tap(tester, other(1));
      await tap(tester, tab(2));
      expect(
        find.text('Other is chosen, but nothing is written yet'),
        findsOneWidget,
      );
      expect(find.text('Postgres, Other: DuckDB'), findsOneWidget);
      await tap(tester, send);
      expect(rooms.sent, isEmpty);
      await tap(tester, tab(1));
      await tester.enterText(field(1), 'By hand');
      await tester.pump();

      // A new page and another chat in between.
      rooms.say('Something else');
      rooms.changes.add('app');
      await settle(tester);
      await tester.pumpWidget(const SizedBox());
      await show();
      expect(find.text('By hand'), findsOneWidget);
      await tap(tester, tab(2));
      expect(find.text('Unit, Other: By hand'), findsOneWidget);
      rooms.refuse = true;
      await tap(tester, send);
      await settle(tester);
      expect(find.text('Postgres, Other: DuckDB'), findsOneWidget);
      rooms.refuse = false;
      await tap(tester, send);
      rooms.changes.add('app');
      await settle(tester);
      expect(rooms.sent.last['choices'], [
        [1],
        [0],
      ]);
      expect(rooms.sent.last['own'], ['DuckDB', 'By hand']);
      expect(send, findsNothing);
      expect(find.text('Postgres, Other: DuckDB'), findsOneWidget);
      expect(find.text('Unit, Other: By hand'), findsOneWidget);
      expect(tester.takeException(), isNull);
      await close(tester);
    });
  }

  testWidgets('a phone keyboard does not cover the words', (tester) async {
    final rooms = AskingRooms();
    addTearDown(tester.view.reset);
    tester.view
      ..physicalSize = const Size(400, 800)
      ..devicePixelRatio = 1;
    await tester.pumpWidget(rooms.panel(expanded: false, phone: true));
    await settle(tester);
    await tap(tester, other(0));
    for (final height in [80.0, 160.0, 240.0, 300.0]) {
      tester.view.viewInsets = FakeViewPadding(bottom: height);
      await tester.pump(const Duration(milliseconds: 50));
    }
    for (var at = 0; at < 10; at++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
    final composer = tester.getTopLeft(
      find.byKey(const Key('management-room-composer')),
    );
    expect(tester.getBottomLeft(field(0)).dy, lessThanOrEqualTo(composer.dy));
    expect(tester.getTopLeft(field(0)).dy, greaterThan(0));
    await close(tester);
  });

  testWidgets('an older Host and a question of the Host have no Other', (
    tester,
  ) async {
    for (final rooms in [
      AskingRooms(own: false),
      AskingRooms(first: 'Close Codex?'),
    ]) {
      await tester.pumpWidget(rooms.panel());
      await settle(tester);
      expect(option(0, 0), findsOneWidget);
      expect(other(0), findsNothing);
      await close(tester);
    }
  });

  testWidgets('choices alone are sent as before', (tester) async {
    final rooms = AskingRooms();
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    await tap(tester, option(0, 0));
    await tap(tester, next);
    await tap(tester, option(1, 1));
    await tap(tester, next);
    await tap(tester, send);
    await settle(tester);
    expect(rooms.sent.single.containsKey('own'), isFalse);
    await close(tester);
  });
}
