import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

Rooms _rooms({bool open = true, String? details}) {
  final rooms = Rooms()
    ..unread = 0
    ..host.memory.selectedRoom = '';
  rooms.say(
    'Which database?',
    more: {
      'author': 'bot',
      'authorId': bot,
      'authorName': 'Scout',
      'question': {
        'open': open,
        'details': ?details,
        'items': [
          {
            'question': 'Which database?',
            'multiple': false,
            'options': [
              {'label': 'Keep SQLite', 'description': 'Nothing to move'},
              {'label': 'Postgres', 'description': ''},
            ],
          },
        ],
        if (!open)
          'answers': [
            [0],
          ],
      },
    },
  );
  return rooms;
}

Future<void> _show(WidgetTester tester, Rooms rooms) async {
  await tester.pumpWidget(rooms.panel());
  await settle(tester);
}

/// Drags the mouse across [words] and gives back what Ctrl+C then copies.
Future<String?> _copied(WidgetTester tester, Finder words) async {
  String? copied;
  tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
    SystemChannels.platform,
    (call) async {
      if (call.method == 'Clipboard.setData') {
        copied = (call.arguments as Map)['text'] as String?;
      }
      return null;
    },
  );
  final rect = tester.getRect(words);
  final mouse = await tester.startGesture(
    rect.centerLeft + const Offset(1, 0),
    kind: PointerDeviceKind.mouse,
  );
  await tester.pump();
  await mouse.moveTo(rect.centerRight - const Offset(1, 0));
  await tester.pump();
  await mouse.up();
  await tester.pump();
  await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
  await tester.sendKeyEvent(LogicalKeyboardKey.keyC);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
  await tester.pump();
  return copied;
}

const _more = Key('management-folded-text');

void main() {
  testWidgets('words of an answered question can be copied', (tester) async {
    await _show(tester, _rooms(open: false, details: 'Why this matters'));

    for (final words in const [
      'Why this matters',
      'Which database?',
      'Nothing to move',
    ]) {
      expect(await _copied(tester, find.text(words)), isNotEmpty);
    }
    await close(tester);
  });

  testWidgets('marking a choice does not choose it, a click does', (
    tester,
  ) async {
    await _show(tester, _rooms());

    expect(await _copied(tester, find.text('Keep SQLite')), isNotEmpty);
    expect(find.byIcon(Icons.radio_button_checked), findsNothing);
    await tester.tap(find.text('Keep SQLite'));
    await tester.pump();
    expect(find.byIcon(Icons.radio_button_checked), findsOne);
    await close(tester);
  });

  testWidgets('a computer shows an explanation of some lines in full', (
    tester,
  ) async {
    await _show(
      tester,
      _rooms(details: List.filled(7, 'One more line').join('\n')),
    );
    expect(find.byKey(_more), findsNothing);
    await close(tester);
  });

  testWidgets('a very long explanation folds and can be opened', (
    tester,
  ) async {
    await _show(
      tester,
      _rooms(details: List.filled(80, 'One more line').join('\n')),
    );
    final more = find.byKey(_more, skipOffstage: false);
    expect(more, findsOne);
    expect(
      find.descendant(
        of: more,
        matching: find.byIcon(Icons.expand_more, skipOffstage: false),
        skipOffstage: false,
      ),
      findsOne,
    );
    await close(tester);
  });
}
