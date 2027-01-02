import 'dart:async';
import 'dart:math' as math;

import 'package:alera_management_ui/src/management_end_viewport.dart';
import 'package:alera_management_ui/src/management_message_rail.dart';
import 'package:alera_management_ui/src/management_room_entry.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' show Rooms, bot, close, input, settle;

/// A long group chat, and what the lead is saying right now.
class LongRoom extends Rooms {
  LongRoom({int count = 40}) {
    final rooms = host.answers['rooms']!;
    host.answers['rooms'] = (request) {
      final answer = rooms(request) as Map<String, Object?>;
      (answer['room'] as Map<String, Object?>).addAll({
        'readSequence': readUpTo,
        'unread': [
          for (final message in messages)
            if (message['author'] != 'user' &&
                (message['sequence']! as int) > readUpTo)
              message,
        ].length,
        'liveReplies': true,
        'live': [
          if (live case final text?)
            {'botId': bot, 'name': 'Scout', 'text': text},
        ],
      });
      return answer;
    };
    host.answers['markRoomRead'] = (request) {
      readUpTo = math.max(readUpTo, request['sequence']! as int);
      changes.add(null);
      return {'saved': true};
    };
    host.memory.selectedRoom = '';
    for (var i = 0; i < count; i++) {
      add('Entry $i', lines: i % 4);
    }
    readUpTo = count;
  }
  String? live;

  /// The newest message that was seen.
  @override
  int readUpTo = 0;

  void add(String text, {int lines = 0, bool mine = false}) => say(
    [text, for (var i = 0; i < lines; i++) 'and more'].join('\n\n'),
    more: mine
        ? const {'author': 'user', 'authorName': 'You'}
        : const {'author': 'bot', 'authorName': 'Scout', 'authorId': bot},
  );
}

Finder entry(String text) => find.text(text, findRichText: true);
double top(WidgetTester tester, String text) =>
    tester.getTopLeft(entry(text).first).dy;

Future<void> open(
  WidgetTester tester,
  Rooms rooms, {
  bool phone = false,
}) async {
  await tester.pumpWidget(
    // The header of a phone takes 16 px more than the row its height was
    // first chosen for, so its panel gets them back.
    rooms.panel(phone: phone, expanded: !phone, height: phone ? 604 : null),
  );
  await settle(tester);
}

Future<void> wheel(WidgetTester tester, double by) async {
  await tester.sendEventToBinding(
    PointerScrollEvent(
      position: tester.getCenter(find.byType(ManagementChatScrollView).first),
      scrollDelta: Offset(0, by),
    ),
  );
  await tester.pump();
}

/// Checks every frame, because a jump that is taken back is seen too.
Future<void> stays(
  WidgetTester tester,
  Rooms rooms,
  String text,
  VoidCallback change,
) async {
  final before = top(tester, text);
  change();
  rooms.changes.add(null);
  for (var frame = 0; frame < 20; frame++) {
    await tester.pump(const Duration(milliseconds: 16));
    expect(top(tester, text), moreOrLessEquals(before, epsilon: 0.01));
  }
}

/// The uppermost entry that is on screen from its first line on.
String visible(WidgetTester tester) {
  final area = tester.getRect(find.byType(ManagementChatScrollView).first);
  final words = [
    for (final element in find.textContaining('Entry').evaluate())
      if (tester.getTopLeft(find.byElementPredicate((e) => e == element)).dy
          case final at when at > area.top + 30 && at < area.bottom - 30)
        (at: at, text: (element.widget as Text).textSpan!.toPlainText()),
  ]..sort((a, b) => a.at.compareTo(b.at));
  return words.first.text;
}

/// How far the lowest line is from the end of the view.
double under(WidgetTester tester, String text) =>
    tester.getRect(find.byType(ManagementChatScrollView).first).bottom -
    [
      for (final element in entry(text).evaluate())
        tester.getBottomLeft(find.byElementPredicate((e) => e == element)).dy,
    ].reduce(math.max);

void main() {
  final newMessages = find.text('New Messages');
  final latest = find.byTooltip('Jump to latest message');

  testWidgets('messages arrive below someone who reads further up', (
    tester,
  ) async {
    final rooms = LongRoom();
    await open(tester, rooms);
    expect(entry('Entry 39').hitTestable(), findsOneWidget);
    expect(latest, findsNothing);
    await wheel(tester, -700);
    await settle(tester);
    expect(latest, findsOneWidget);
    expect(newMessages, findsNothing);
    final text = visible(tester);
    for (var i = 40; i < 45; i++) {
      await stays(tester, rooms, text, () => rooms.add('Entry $i', lines: 3));
    }
    expect(newMessages, findsOneWidget);
    // Coming back by hand ends in the same place as the button.
    await stays(tester, rooms, text, () {});
    await tester.tap(newMessages);
    await settle(tester);
    expect(entry('Entry 44').hitTestable(), findsOneWidget);
    expect(latest, findsNothing);
    rooms.add('Entry 45', lines: 5);
    rooms.changes.add(null);
    await settle(tester);
    expect(under(tester, 'and more'), inInclusiveRange(0, 60));
    await close(tester);
  });

  testWidgets('a growing answer moves nobody who reads', (tester) async {
    final rooms = LongRoom();
    await open(tester, rooms);
    void grow(int lines) => rooms.live = [
      'Live words',
      for (var i = 0; i < lines; i++) 'line $i',
    ].join('\n\n');
    // At the end every frame ends with the newest line.
    for (var lines = 0; lines < 40; lines += 4) {
      grow(lines);
      rooms.changes.add(null);
      await settle(tester);
      expect(
        entry(lines == 0 ? 'Live words' : 'line ${lines - 1}').hitTestable(),
        findsOneWidget,
      );
      expect(latest, findsNothing);
    }
    // Inside the answer, whose start is far above.
    await wheel(tester, -200);
    await settle(tester);
    expect(entry('Live words').hitTestable(), findsNothing);
    for (var lines = 40; lines < 60; lines += 5) {
      await stays(tester, rooms, 'line 28', () => grow(lines));
    }
    expect(newMessages, findsOneWidget);
    // It becomes a message, in whatever order both are read.
    final words = rooms.live!;
    rooms
      ..live = null
      ..say(
        words,
        more: {'author': 'bot', 'authorName': 'Scout', 'authorId': bot},
      );
    await stays(tester, rooms, 'line 28', () {});
    // Above it.
    await wheel(tester, -2600);
    await settle(tester);
    final text = visible(tester);
    for (var lines = 0; lines < 20; lines += 5) {
      await stays(tester, rooms, text, () => grow(lines));
    }
    await close(tester);
  });

  testWidgets('entries that change their height move nobody who reads', (
    tester,
  ) async {
    final rooms = LongRoom();
    await open(tester, rooms);
    await wheel(tester, -700);
    await settle(tester);
    final text = visible(tester);
    final at = int.parse(text.split(' ').last);
    void longer(int index) => rooms.messages[index] = {
      ...rooms.messages[index],
      'text': '${rooms.messages[index]['text']}\n\nwith\n\nan\n\naddition',
    };
    for (final near in [-1, 1, -2, 2, -6, 6, 39 - at]) {
      await stays(tester, rooms, text, () => longer(at + near));
    }
    // Back at the end, which stays at the end.
    await tester.tap(latest);
    await settle(tester);
    for (var i = 37; i < 40; i++) {
      longer(i);
      rooms.changes.add(null);
      await settle(tester);
      expect(under(tester, 'addition'), inInclusiveRange(0, 60));
    }
    // Someone starts to work, which takes a line from the height.
    await wheel(tester, -700);
    await settle(tester);
    final other = visible(tester);
    await stays(tester, rooms, other, () {
      rooms.leadSettings = {
        'id': bot,
        'name': 'Lead',
        'provider': 'claude',
        'phase': 'running',
      };
    });
    expect(find.byKey(const Key('management-room-working')), findsOneWidget);
    await close(tester);
  });

  testWidgets('older pages load above the reader', (tester) async {
    final rooms = LongRoom(count: 90)..page = 30;
    await open(tester, rooms);
    for (var i = 0; i < 40 && entry('Entry 62').evaluate().isEmpty; i++) {
      await wheel(tester, -150);
    }
    final before = top(tester, 'Entry 62');
    await settle(tester);
    expect(top(tester, 'Entry 62'), before);
    expect(
      rooms.host.requests.where(
        (request) => request.$2['beforeSequence'] != null,
      ),
      isNotEmpty,
    );
    // Down to the end by hand, and it follows again.
    for (var i = 0; i < 60; i++) {
      await wheel(tester, 400);
    }
    await settle(tester);
    expect(latest, findsNothing);
    rooms.add('Entry 90');
    rooms.changes.add(null);
    await settle(tester);
    expect(entry('Entry 90').hitTestable(), findsOneWidget);
    await close(tester);
  });

  testWidgets('what the user sends leads back to the end', (tester) async {
    final rooms = LongRoom();
    await open(tester, rooms);
    await wheel(tester, -900);
    await settle(tester);
    await tester.enterText(input, 'And now');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await settle(tester);
    expect(entry('And now').hitTestable(), findsOneWidget);
    expect(latest, findsNothing);
    await close(tester);
  });

  testWidgets('a finger that still moves is not disturbed', (tester) async {
    final rooms = LongRoom();
    await open(tester, rooms, phone: true);
    final finger = await tester.startGesture(
      tester.getCenter(find.byType(ManagementChatScrollView).first),
    );
    for (var i = 0; i < 22; i++) {
      await finger.moveBy(const Offset(0, 25));
      await tester.pump(const Duration(milliseconds: 16));
    }
    final text = visible(tester);
    var before = top(tester, text);
    for (var i = 40; i < 44; i++) {
      rooms.add('Entry $i', lines: 2);
      rooms.changes.add(null);
      await finger.moveBy(const Offset(0, 5));
      await tester.pump(const Duration(milliseconds: 16));
      expect(top(tester, text), moreOrLessEquals(before + 5, epsilon: 0.01));
      before = top(tester, text);
    }
    await finger.up();
    await settle(tester);
    expect(newMessages, findsOneWidget);
    await close(tester);
  });

  testWidgets('the rail leads to the messages of the user', (tester) async {
    final rooms = LongRoom(count: 0);
    for (var i = 0; i < 60; i++) {
      i % 6 == 0
          ? rooms.add('Question $i', mine: true)
          : rooms.add('Entry $i', lines: i % 5);
    }
    rooms.readUpTo = 60;
    // The list of conversations takes a part of the width.
    tester.view.physicalSize = const Size(1200, 700);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final app = rooms.panel() as MaterialApp;
    final panel = ((app.home! as Scaffold).body! as SizedBox).child;
    await tester.pumpWidget(MaterialApp(home: Scaffold(body: panel)));
    await settle(tester);
    final rail = find.byType(ManagementMessageRail);
    expect(rail, findsOneWidget);
    final list = tester.widget<ManagementMessageRail>(rail);
    expect(
      [for (final item in list.items) item.text],
      [for (var i = 0; i < 60; i += 6) 'Question $i'],
    );
    expect(list.current.value, 'message-55');
    await tester.tap(
      find.descendant(of: rail, matching: find.byType(InkWell)).last,
    );
    await settle(tester);
    await settle(tester);
    expect(entry('Question 0').hitTestable(), findsOneWidget);
    expect(list.current.value, 'message-1');
    await tester.tap(
      find.descendant(of: rail, matching: find.byType(InkWell)).first,
    );
    await settle(tester);
    await settle(tester);
    expect(entry('Question 54').hitTestable(), findsOneWidget);
    await close(tester);

    // Too narrow for it, as in the chat of a Bot.
    await tester.pumpWidget(rooms.panel(phone: true, expanded: false));
    await settle(tester);
    expect(rail, findsNothing);
    await close(tester);
  });

  testWidgets('words stay until their message is there, and are said once', (
    tester,
  ) async {
    final rooms = LongRoom();
    await open(tester, rooms);
    rooms.live = [for (var i = 0; i < 40; i++) 'line $i'].join('\n\n');
    rooms.changes.add(null);
    await settle(tester);
    await wheel(tester, -300);
    await settle(tester);
    // The state of the room is read before the message.
    final messages = rooms.host.answers['roomMessages']!;
    final late = Completer<void>();
    rooms.host.answers['roomMessages'] = (request) async {
      await late.future;
      return messages(request);
    };
    final words = rooms.live!;
    await stays(tester, rooms, 'line 28', () => rooms.live = null);
    rooms.say(
      words,
      more: {'author': 'bot', 'authorName': 'Scout', 'authorId': bot},
    );
    await stays(tester, rooms, 'line 28', late.complete);
    expect(entry('line 28'), findsOneWidget);
    // The other way round.
    rooms.live = words;
    await stays(tester, rooms, 'line 28', () {});
    expect(entry('line 28'), findsOneWidget);
    await close(tester);
  });

  testWidgets('nothing is drawn again when nothing changed', (tester) async {
    final rooms = LongRoom();
    await open(tester, rooms);
    ManagementRoomEntry drawn() => tester
        .widgetList<ManagementRoomEntry>(find.byType(ManagementRoomEntry))
        .last;
    final before = drawn();
    await tester.enterText(input, 'Some words');
    await settle(tester);
    expect(drawn(), same(before));
    rooms.changes.add(null);
    await settle(tester);
    expect(drawn(), same(before));
    rooms.add('Entry 40');
    rooms.changes.add(null);
    await settle(tester);
    expect(drawn(), isNot(same(before)));
    await close(tester);
  });
}
