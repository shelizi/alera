import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

const writer = '44444444-4444-4444-8444-444444444444';

/// Two Bots beside each other, on a Host that sends to both at once.
class SeveralBots extends Rooms {
  SeveralBots({List<String> features = const ['severalBots', 'undo']}) {
    host.memory.selectedRoom = '';
    extra = {'features': features, 'undoSeconds': 3};
    host.answers['bots'] = (_) => {
      'revision': 1,
      'bots': [
        for (final (id, name) in [(bot, 'Scout'), (writer, 'Writer')])
          {
            'id': id,
            'name': name,
            'purpose': '',
            'avatar': 'robot',
            'pinned': false,
            'archived': false,
            'sessionIds': <Object?>[],
          },
      ],
      'schedules': <Object?>[],
    };
    host.answers['cancelRoomMessage'] = (_) => {'saved': true};
    host.answers['postRoomMessage'] = (request) {
      posted.add(request);
      final many = request['alsoTo'] != null;
      say(
        request['text'] as String,
        id: request['messageId'] as String,
        more: {
          'author': 'user',
          'authorName': 'You',
          'target': _to(bot, 'Scout'),
          'delivery': 'queued',
          'heldUntil': '2026-12-25T10:00:03Z',
          if (many)
            'targets': [
              _to(bot, 'Scout', 'queued'),
              _to(writer, 'Writer', 'queued'),
            ],
        },
      );
      return {'message': messages.last};
    };
  }

  static ManagementJson _to(String id, String name, [String? delivery]) => {
    'kind': 'bot',
    'id': id,
    'name': name,
    'delivery': ?delivery,
  };

  /// The first Bot has answered, the second is at it.
  void oneAnswers() {
    say(
      'Can it go out today?',
      more: {
        'author': 'user',
        'authorName': 'You',
        'target': _to(bot, 'Scout'),
        'delivery': 'answered',
        'targets': [
          _to(bot, 'Scout', 'answered'),
          _to(writer, 'Writer', 'answering'),
        ],
      },
    );
    say('Yes, nothing blocks it.');
  }
}

Finder chip(String id) => find.byKey(ValueKey('management-recipient-$id'));

Future<void> name(WidgetTester tester, String text, String offer) async {
  await tester.enterText(input, text);
  await tester.pump();
  await tester.tap(find.text(offer).last);
  await tester.pump();
}

Future<void> send(WidgetTester tester) async {
  await tester.tap(find.byKey(const Key('management-room-send')));
  await settle(tester);
}

String written(WidgetTester tester) =>
    tester.widget<TextField>(input).controller!.text;

void main() {
  testWidgets('one message goes to several Bots, and undo names them again', (
    tester,
  ) async {
    final rooms = SeveralBots();
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    await name(tester, '@Sco', 'Scout');
    expect(chip(bot), findsNothing);
    await name(tester, '@Wri', 'Writer');
    expect(chip(bot), findsOneWidget);
    expect(chip(writer), findsOneWidget);
    // Naming one again changes nothing.
    await name(tester, '@Wri', 'Writer');
    expect(chip(writer), findsOneWidget);
    await tester.enterText(input, 'Can it go out?');
    await tester.pump();
    await send(tester);
    expect(rooms.posted.single['target'], {'kind': 'bot', 'id': bot});
    expect(rooms.posted.single['alsoTo'], [writer]);
    expect(chip(bot), findsNothing);
    expect(
      find.textContaining('@Scout @Writer Can it', findRichText: true),
      findsWidgets,
    );

    await tester.tap(find.text('Undo'));
    await settle(tester);
    expect(written(tester), 'Can it go out?');
    await tester.tap(
      find.descendant(of: chip(bot), matching: find.byType(IconButton)),
    );
    await tester.pump();
    await send(tester);
    expect(rooms.posted.last['target'], {'kind': 'bot', 'id': writer});
    expect(rooms.posted.last.containsKey('alsoTo'), isFalse);
    await close(tester);
  });

  testWidgets('each Bot shows how far it is', (tester) async {
    final rooms = SeveralBots()..oneAnswers();
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    expect(find.text('Answered'), findsOneWidget);
    final line = find.byWidgetPredicate(
      (widget) =>
          '${widget.key}'.contains('management-sent-to-') &&
          '${widget.key}'.contains(writer),
    );
    expect(
      find.descendant(of: line, matching: find.text('Working')),
      findsOneWidget,
    );
    await close(tester);
  });

  testWidgets('with an older Host another name takes the place of the first', (
    tester,
  ) async {
    final rooms = SeveralBots(features: const ['undo']);
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    await name(tester, '@Sco', 'Scout');
    await name(tester, '@Wri', 'Writer');
    expect(chip(bot), findsNothing);
    await tester.enterText(input, 'Hi');
    await tester.pump();
    await send(tester);
    expect(rooms.posted.single['target'], {'kind': 'bot', 'id': writer});
    expect(rooms.posted.single.containsKey('alsoTo'), isFalse);
    await close(tester);
  });

  testWidgets('on a phone every name stands in the text', (tester) async {
    final rooms = SeveralBots();
    await tester.pumpWidget(rooms.panel(phone: true));
    await settle(tester);
    await name(tester, '@Sco', 'Scout');
    await name(tester, '${written(tester)}@Wri', 'Writer');
    expect(written(tester), '@Scout @Writer ');
    await tester.enterText(input, '@Scout @Writer Go on');
    await tester.pump();
    await send(tester);
    expect(rooms.posted.single['text'], 'Go on');
    expect(rooms.posted.single['alsoTo'], [writer]);

    await tester.tap(find.text('Undo'));
    await settle(tester);
    expect(written(tester), '@Scout @Writer Go on');
    await tester.enterText(input, '@Scout @Write Go on');
    await tester.pump();
    await send(tester);
    expect(rooms.posted.last['target'], {'kind': 'bot', 'id': bot});
    expect(rooms.posted.last.containsKey('alsoTo'), isFalse);
    await close(tester);
  });
}
