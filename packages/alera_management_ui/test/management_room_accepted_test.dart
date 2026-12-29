import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_end_viewport.dart';
import 'package:alera_management_ui/src/management_room_entry.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_room_scroll_test.dart'
    show LongRoom, entry, open, stays, visible, wheel;
import 'management_rooms_test.dart' show Rooms, bot, close, settle, worker;

const checked = 'Ran all tests.';
final onCard = find.text('What was checked: $checked');
final link = find.widgetWithText(TextButton, 'View Report');

/// The Host names the report, which may not be loaded.
class NamedReport extends LongRoom {
  NamedReport({super.count});

  @override
  List<ManagementJson> get work => [
    {...super.work.single, 'reportMessageId': 'message-6'},
  ];
}

void accept(Rooms rooms, {String text = checked}) {
  rooms
    ..owner = bot
    ..state = 'accepted'
    ..acceptedBy = 'bot'
    ..evidence = checked
    ..say(
      text,
      id: 'accepted',
      more: const {
        'author': 'bot',
        'authorId': bot,
        'authorName': 'Scout',
        'event': 'accepted',
        'assignmentId': worker,
      },
    );
}

/// The entry of a message, with its heading.
Finder message(String id) => find.byWidgetPredicate(
  (widget) => widget is ManagementRoomEntry && widget.message.id == id,
);

/// An acceptance right below its report shows only in the card. One further
/// down shows and leads back.
void main() {
  Future<void> rest(WidgetTester tester) async {
    await settle(tester);
    await tester.pumpAndSettle(const Duration(milliseconds: 50));
  }

  bool marked(WidgetTester tester, String id) =>
      tester.widget<ManagementRoomEntry>(message(id)).marked;

  for (final phone in [false, true]) {
    final device = phone ? 'phone' : 'desktop';

    testWidgets('$device: right below its report only the card says it', (
      tester,
    ) async {
      final rooms = LongRoom(count: 3)
        ..report('Build fixed')
        ..readUpTo = 4;
      await open(tester, rooms, phone: phone);
      accept(rooms);
      rooms.changes.add(null);
      await rest(tester);
      expect(onCard, findsOneWidget);
      expect(message('accepted'), findsNothing);
      expect(link, findsNothing);
      // It is read although nobody sees it.
      expect(rooms.readUpTo, 5);

      rooms.add('Something else');
      rooms.changes.add(null);
      await rest(tester);
      expect(message('accepted'), findsNothing);
      await close(tester);
    });

    testWidgets('$device: further down it leads back to an old card', (
      tester,
    ) async {
      final rooms = NamedReport(count: 5)..report('Build fixed');
      for (var i = 0; i < 90; i++) {
        rooms.add('Later $i', lines: i % 3);
      }
      accept(rooms);
      rooms.readUpTo = rooms.messages.length;
      rooms.host.answers['roomRelations'] = (request) => {
        'messages': [
          for (final message in rooms.messages)
            if (message['id'] == request['messageId']) message,
        ],
        'assignments': rooms.work,
      };
      await open(tester, rooms, phone: phone);
      expect(message('accepted'), findsOneWidget);
      expect(message('message-6'), findsNothing);
      await tester.tap(link);
      await rest(tester);
      expect(message('message-6').hitTestable(), findsOneWidget);
      expect(onCard, findsOneWidget);
      await tester.pump(const Duration(seconds: 3));
      await close(tester);
    });
  }

  testWidgets('all of a long acceptance is on the card', (tester) async {
    final rooms = LongRoom(count: 0)..report('Build fixed');
    accept(rooms, text: '$checked And the rest of it.');
    await open(tester, rooms);
    expect(
      find.text('What was checked: $checked And the rest of it.'),
      findsOneWidget,
    );
    expect(message('accepted'), findsNothing);
    await close(tester);
  });

  testWidgets('it shows when the card does not say it', (tester) async {
    for (final change in <void Function(Rooms)>[
      (rooms) => rooms.evidence = '',
      (rooms) => rooms.evidence = 'Something else',
      (rooms) => rooms.acceptedBy = 'user',
    ]) {
      final rooms = LongRoom(count: 0)..report('Build fixed');
      accept(rooms);
      change(rooms);
      await open(tester, rooms);
      expect(message('accepted'), findsOneWidget);
      // The report is right above it.
      expect(link, findsNothing);
      await close(tester);
    }
  });

  testWidgets('what leads to a hidden one shows its card', (tester) async {
    final rooms = LongRoom(count: 5)..report('Build fixed');
    accept(rooms);
    for (var i = 0; i < 30; i++) {
      rooms.add('Later $i', lines: i % 3);
    }
    rooms
      ..say(
        'Thanks',
        more: const {
          'author': 'user',
          'authorName': 'You',
          'replyTo': 'accepted',
          'quote': {'authorName': 'Scout', 'text': checked},
        },
      )
      ..readUpTo = rooms.messages.length;
    await open(tester, rooms);
    expect(message('message-6').hitTestable(), findsNothing);
    await tester.tap(
      find.byKey(ValueKey('management-quote-${rooms.messages.last['id']}')),
    );
    var seen = false;
    for (var frame = 0; frame < 120 && !seen; frame++) {
      await tester.pump(const Duration(milliseconds: 16));
      seen =
          message('message-6').hitTestable().evaluate().isNotEmpty &&
          marked(tester, 'message-6');
    }
    expect(seen, isTrue);
    await tester.pump(const Duration(seconds: 3));
    await close(tester);
  });

  final line = find.byKey(const Key('management-room-unread'));
  double end(WidgetTester tester) =>
      tester.getRect(find.byType(ManagementChatScrollView).first).bottom;

  /// The card is what was seen last, with only the line below it.
  void startsAtCard(WidgetTester tester) {
    final card = tester.getBottomLeft(message('message-21')).dy;
    expect(end(tester) - card, inInclusiveRange(30, 40));
    expect(tester.getTopLeft(line).dy, inInclusiveRange(card, end(tester)));
    expect(
      tester.getTopLeft(line).dy,
      lessThan(tester.getTopLeft(entry('Later 0')).dy),
    );
    expect(message('accepted'), findsNothing);
    expect(onCard, findsOneWidget);
  }

  void later(LongRoom rooms) {
    for (var i = 0; i < 30; i++) {
      rooms.add('Later $i', lines: i % 3);
    }
  }

  testWidgets('new messages start at the card of a hidden one', (tester) async {
    final rooms = LongRoom(count: 20)
      ..report('Build fixed')
      ..readUpTo = 21;
    accept(rooms);
    later(rooms);
    await open(tester, rooms);
    await rest(tester);
    startsAtCard(tester);
    // It was read with its card.
    await tester.pump(const Duration(milliseconds: 400));
    expect(rooms.readUpTo, 22);
    await stays(tester, rooms, 'Build fixed', () => rooms.add('Later 30'));
    await close(tester);
  });

  testWidgets('a hidden one that was read leaves the start at its card', (
    tester,
  ) async {
    final rooms = LongRoom(count: 20)..report('Build fixed');
    accept(rooms);
    rooms.readUpTo = 22;
    later(rooms);
    await open(tester, rooms);
    await rest(tester);
    startsAtCard(tester);
    await close(tester);
  });

  testWidgets('accepted while nobody looks, reading goes on at the card', (
    tester,
  ) async {
    final rooms = LongRoom(count: 20)
      ..report('Build fixed')
      ..readUpTo = 21;
    await open(tester, rooms);
    final binding = tester.binding
      ..handleAppLifecycleStateChanged(AppLifecycleState.inactive)
      ..handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    await tester.pump();
    accept(rooms);
    later(rooms);
    rooms.changes.add(null);
    await rest(tester);
    expect(rooms.readUpTo, 21);
    binding
      ..handleAppLifecycleStateChanged(AppLifecycleState.inactive)
      ..handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await rest(tester);
    startsAtCard(tester);
    await close(tester);
  });

  testWidgets('a place at an acceptance that is hidden later is on its card', (
    tester,
  ) async {
    final rooms = LongRoom(count: 20)..report('Build fixed');
    accept(rooms);
    later(rooms);
    rooms
      ..readUpTo = rooms.messages.length
      ..evidence = '';
    await open(tester, rooms);
    for (
      var i = 0;
      i < 60 && message('accepted').hitTestable().evaluate().isEmpty;
      i++
    ) {
      await wheel(tester, -100);
      await settle(tester);
    }
    final view = tester.getRect(find.byType(ManagementChatScrollView).first);
    await wheel(
      tester,
      tester.getTopLeft(message('accepted')).dy + 5 - view.top,
    );
    await rest(tester);
    await close(tester);
    rooms.evidence = checked;
    await open(tester, rooms);
    await rest(tester);
    expect(message('accepted'), findsNothing);
    expect(
      tester.getBottomLeft(message('message-21')).dy,
      inInclusiveRange(view.top, view.bottom),
    );
    expect(message('message-21').hitTestable(), findsOneWidget);
    await close(tester);
  });

  testWidgets('nothing moves for someone who reads further up', (tester) async {
    final rooms = LongRoom()
      ..report('Build fixed')
      ..readUpTo = 41;
    await open(tester, rooms);
    await wheel(tester, -900);
    await settle(tester);
    await stays(tester, rooms, visible(tester), () => accept(rooms));
    await stays(tester, rooms, visible(tester), () => rooms.add('Entry 41'));
    await close(tester);
  });
}
