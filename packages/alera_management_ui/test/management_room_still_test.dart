import 'package:alera_management_ui/src/management_end_viewport.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_room_scroll_test.dart' hide main;
import 'management_rooms_test.dart' show close, input, settle;

/// Nothing that is written or changes moves what someone reads, on a phone and
/// on a computer. Every frame is measured.
void main() {
  final view = find.byType(ManagementChatScrollView);
  final toEnd = find.byTooltip('Jump to latest message');

  void grow(LongRoom rooms, int at, {int by = 2}) => rooms.messages[at] = {
    ...rooms.messages[at],
    'text': '${rooms.messages[at]['text']}${'\n\nand more' * by}',
  };

  /// The furthest [text] is from its place in any of the next frames.
  Future<double> jump(
    WidgetTester tester,
    LongRoom rooms,
    String text,
    VoidCallback change,
  ) async {
    final before = top(tester, text);
    var furthest = 0.0;
    change();
    rooms.changes.add(null);
    for (var frame = 0; frame < 30; frame++) {
      await tester.pump(const Duration(milliseconds: 16));
      if (entry(text).evaluate().isEmpty) return double.infinity;
      final moved = top(tester, text) - before;
      if (moved.abs() > furthest.abs()) furthest = moved;
    }
    return furthest;
  }

  for (final phone in [false, true]) {
    final device = phone ? 'phone' : 'desktop';

    testWidgets('$device: a message that is cut above may grow', (
      tester,
    ) async {
      final rooms = LongRoom();
      await open(tester, rooms, phone: phone);
      await wheel(tester, -900);
      await settle(tester);
      // The next message starts just below the edge, so the last line of the
      // one before it is cut.
      final area = tester.getRect(view.first);
      final next = visible(tester);
      while (top(tester, next) > area.top + 50) {
        await wheel(tester, 10);
      }
      await settle(tester);
      final cut = int.parse(next.split(' ')[1]) - 1;
      final moved = await jump(tester, rooms, next, () => grow(rooms, cut));
      expect(moved, 0, reason: 'moved by $moved px');
      await close(tester);
    });

    testWidgets('$device: close to the end is not the end', (tester) async {
      final rooms = LongRoom();
      await open(tester, rooms, phone: phone);
      grow(rooms, 39);
      rooms.changes.add(null);
      await settle(tester);
      await wheel(tester, -40);
      await settle(tester);
      final text = visible(tester);
      // The last message gets shorter, so its end comes into view.
      rooms.messages[39] = {...rooms.messages[39], 'text': 'Entry 39'};
      rooms.changes.add(null);
      await tester.pumpAndSettle();
      final moved = await jump(tester, rooms, text, () {
        for (var i = 40; i < 46; i++) {
          rooms.add('Entry $i', lines: 2);
        }
      });
      expect(moved, 0, reason: 'moved by $moved px');
      expect(toEnd, findsOneWidget);
      await close(tester);
    });

    for (final up in [20.0, 70.0, 110.0]) {
      testWidgets('$device: a message above a short answer, $up px up', (
        tester,
      ) async {
        final rooms = LongRoom();
        rooms.messages[39] = {
          ...rooms.messages[39],
          'text': 'Entry 39\n\nTail 1\n\nTail 2',
        };
        await open(tester, rooms, phone: phone);
        rooms
          ..live = 'Line 0\n\nLine 1\n\nLine 2'
          ..changes.add(null);
        await settle(tester);
        await wheel(tester, -up);
        await settle(tester);
        // The uppermost line, which on a phone is inside of the last message.
        final area = tester.getRect(view.first);
        final text = [
          for (final text in ['Entry 38', 'Entry 39', 'Tail 1', 'Tail 2'])
            if (entry(text).evaluate().isNotEmpty &&
                top(tester, text) > area.top)
              text,
        ].first;
        final moved = await jump(
          tester,
          rooms,
          text,
          () => rooms.add('Entry 40', lines: 3),
        );
        expect(moved, 0, reason: 'moved by $moved px');
        await close(tester);
      });
    }

    testWidgets('$device: a long message may change above what is read', (
      tester,
    ) async {
      final rooms = LongRoom();
      String long(int above) => [
        for (var i = 0; i < above; i++) 'Above $i',
        for (var i = 0; i < 30; i++) 'Line $i',
      ].join('\n\n');
      rooms.messages[30] = {...rooms.messages[30], 'text': long(4)};
      await open(tester, rooms, phone: phone);
      // Up to the middle of the long message.
      for (var i = 0; i < 40; i++) {
        if (entry('Line 12').evaluate().isNotEmpty &&
            top(tester, 'Line 12') > 200) {
          break;
        }
        await wheel(tester, -100);
      }
      await settle(tester);
      final moved = await jump(
        tester,
        rooms,
        'Line 12',
        () => rooms.messages[30] = {...rooms.messages[30], 'text': long(6)},
      );
      expect(moved, 0, reason: 'moved by $moved px');
      await close(tester);
    });

    testWidgets('$device: a long answer that grows is read in its middle', (
      tester,
    ) async {
      String said(int lines) =>
          [for (var i = 0; i < lines; i++) 'Line $i'].join('\n\n');
      final rooms = LongRoom();
      await open(tester, rooms, phone: phone);
      rooms
        ..live = said(40)
        ..changes.add(null);
      await settle(tester);
      for (var i = 0; i < 40; i++) {
        if (entry('Line 20').evaluate().isNotEmpty &&
            top(tester, 'Line 20') > 200) {
          break;
        }
        await wheel(tester, -60);
      }
      await settle(tester);
      final moved = await jump(tester, rooms, 'Line 20', () {
        rooms
          ..add('Entry 40', lines: 3)
          ..live = said(44);
      });
      expect(moved, 0, reason: 'moved by $moved px');
      await close(tester);
    });

    testWidgets('$device: a composer that grows', (tester) async {
      final rooms = LongRoom();
      await open(tester, rooms, phone: phone);
      await wheel(tester, -900);
      await settle(tester);
      final text = visible(tester);
      await tester.enterText(input, 'one\ntwo\nthree\nfour');
      final moved = await jump(tester, rooms, text, () {});
      expect(moved, 0, reason: 'moved by $moved px');
      await close(tester);
    });

    testWidgets('$device: the end is reached from far up at once', (
      tester,
    ) async {
      final rooms = LongRoom(count: 60);
      await open(tester, rooms, phone: phone);
      for (var i = 0; i < 6; i++) {
        await wheel(tester, -700);
        await settle(tester);
        await tester.tap(toEnd);
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);
        expect(entry('Entry 59').hitTestable(), findsOneWidget);
      }
      await close(tester);
    });
  }

  testWidgets('nothing changes the way of a list that still rolls', (
    tester,
  ) async {
    Future<List<double>> roll({required bool busy}) async {
      final rooms = LongRoom(count: 80);
      await open(tester, rooms, phone: true);
      await tester.fling(view.first, const Offset(0, 200), 2500);
      final way = <double>[];
      for (var frame = 0; frame < 60; frame++) {
        if (busy && frame % 8 == 0) {
          rooms.add('Entry ${80 + frame}', lines: 3);
          grow(rooms, 79);
          rooms.changes.add(null);
        }
        await tester.pump(const Duration(milliseconds: 16));
        final shown = find.textContaining('Entry 7', findRichText: true);
        way.add(tester.getTopLeft(shown.first).dy);
      }
      await tester.pumpAndSettle();
      await close(tester);
      return way;
    }

    final alone = await roll(busy: false);
    final busy = await roll(busy: true);
    for (final (frame, at) in alone.indexed) {
      expect(busy[frame], closeTo(at, 1), reason: 'frame $frame');
    }
  });

  testWidgets('a long absence keeps what is read', (tester) async {
    final rooms = LongRoom();
    await open(tester, rooms);
    await wheel(tester, -900);
    await settle(tester);
    final text = visible(tester);
    final moved = await jump(tester, rooms, text, () {
      for (var i = 40; i < 200; i++) {
        rooms.add('Entry $i', lines: i % 4);
      }
    });
    expect(moved, 0, reason: 'moved by $moved px');
    expect(toEnd, findsOneWidget);
    await close(tester);
  });
}
