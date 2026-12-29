import 'package:alera_management_ui/src/management_end_viewport.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_room_scroll_test.dart';
import 'management_rooms_test.dart' show close, settle;

/// The group chat goes on where it was left. What came while nobody looked is
/// new until someone has seen it.
void main() {
  final line = find.byKey(const Key('management-room-unread'));
  final newMessages = find.text('New Messages');

  double fromTop(WidgetTester tester, Finder finder) =>
      tester.getTopLeft(finder.first).dy -
      tester.getRect(find.byType(ManagementChatScrollView).first).top;

  void arrive(LongRoom rooms, int from, int to) {
    for (var i = from; i < to; i++) {
      rooms.add('Entry $i', lines: i % 4);
    }
    rooms.changes.add(null);
  }

  /// How far above the lower edge the line stands.
  double underLine(WidgetTester tester) =>
      tester.getRect(find.byType(ManagementChatScrollView).first).bottom -
      tester.getTopLeft(line).dy;

  Future<void> rest(WidgetTester tester) async {
    await settle(tester);
    await tester.pump(const Duration(milliseconds: 400));
    await settle(tester);
  }

  for (final phone in [false, true]) {
    final device = phone ? 'phone' : 'desktop';

    testWidgets(
      '$device: opens at the last seen message, with the new ones below',
      (tester) async {
        final rooms = LongRoom();
        await open(tester, rooms, phone: phone);
        expect(entry('Entry 39').hitTestable(), findsOneWidget);
        expect(line, findsNothing);
        await close(tester);
        arrive(rooms, 40, 70);
        await tester.pump();
        expect(rooms.readUpTo, 40);

        await open(tester, rooms, phone: phone);
        await rest(tester);
        expect(entry('Entry 39').hitTestable(), findsOneWidget);
        expect(underLine(tester), inInclusiveRange(0, 40));
        expect(entry('Entry 69').hitTestable(), findsNothing);
        expect(newMessages, findsOneWidget);
        // Only what was on screen counts as seen.
        expect(rooms.readUpTo, 40);

        // More of it with every step down, and all of it at the end.
        await wheel(tester, 400);
        await rest(tester);
        expect(rooms.readUpTo, inInclusiveRange(41, 69));
        await tester.tap(newMessages);
        await rest(tester);
        expect(rooms.readUpTo, 70);
        expect(entry('Entry 69').hitTestable(), findsOneWidget);
        await close(tester);
        await open(tester, rooms, phone: phone);
        expect(line, findsNothing);
        expect(entry('Entry 69').hitTestable(), findsOneWidget);
        await close(tester);
      },
    );

    testWidgets('$device: comes back to where someone read', (tester) async {
      final rooms = LongRoom();
      await open(tester, rooms, phone: phone);
      await wheel(tester, -900);
      await settle(tester);
      final text = visible(tester);
      final at = top(tester, text);
      await close(tester);
      arrive(rooms, 40, 50);
      await tester.pump();
      await open(tester, rooms, phone: phone);
      expect(top(tester, text), moreOrLessEquals(at, epsilon: 1));
      expect(newMessages, findsOneWidget);
      expect(rooms.readUpTo, 40);
      await stays(tester, rooms, text, () => rooms.add('Entry 50', lines: 2));
      await close(tester);
    });
  }

  testWidgets('a few new messages do not move what was seen last', (
    tester,
  ) async {
    final rooms = LongRoom();
    await open(tester, rooms);
    await close(tester);
    arrive(rooms, 40, 42);
    await open(tester, rooms);
    await rest(tester);
    expect(entry('Entry 39').hitTestable(), findsOneWidget);
    expect(entry('Entry 41').hitTestable(), findsNothing);
    expect(newMessages, findsOneWidget);
    await wheel(tester, 400);
    await rest(tester);
    expect(newMessages, findsNothing);
    expect(rooms.readUpTo, 42);
    await close(tester);
  });

  testWidgets('a short chat nobody has read shows all of it', (tester) async {
    final rooms = LongRoom(count: 0);
    arrive(rooms, 0, 3);
    await open(tester, rooms);
    await rest(tester);
    for (var i = 0; i < 3; i++) {
      expect(entry('Entry $i').hitTestable(), findsOneWidget);
    }
    expect(rooms.readUpTo, 3);
    await close(tester);
  });

  testWidgets('a long chat nobody has read starts at its first message', (
    tester,
  ) async {
    final rooms = LongRoom(count: 0);
    arrive(rooms, 0, 30);
    await open(tester, rooms);
    await rest(tester);
    expect(fromTop(tester, line), inInclusiveRange(0, 40));
    expect(entry('Entry 0').hitTestable(), findsOneWidget);
    await close(tester);
  });

  testWidgets('a long absence reads back to what was seen', (tester) async {
    final rooms = LongRoom();
    await open(tester, rooms);
    await close(tester);
    arrive(rooms, 40, 200);
    await open(tester, rooms);
    await rest(tester);
    expect(entry('Entry 39').hitTestable(), findsOneWidget);
    expect(underLine(tester), inInclusiveRange(0, 40));
    await close(tester);
  });

  testWidgets('what is new may only be known later', (tester) async {
    final rooms = LongRoom();
    await open(tester, rooms);
    await close(tester);
    arrive(rooms, 40, 70);
    final answer = rooms.host.answers['rooms']!;
    rooms.host.answers['rooms'] = (_) => throw StateError('away');
    await open(tester, rooms);
    expect(entry('Entry 69').hitTestable(), findsOneWidget);
    rooms.host.answers['rooms'] = answer;
    rooms.changes.add(null);
    await rest(tester);
    expect(underLine(tester), inInclusiveRange(0, 40));
    expect(rooms.readUpTo, 40);
    await close(tester);
  });

  testWidgets('each filter keeps its own place', (tester) async {
    final rooms = LongRoom();
    await open(tester, rooms);
    await wheel(tester, -900);
    await settle(tester);
    final text = visible(tester);
    final at = top(tester, text);
    Future<void> choose(String name) async {
      await tester.tap(find.byKey(const Key('management-room-project')));
      await tester.pumpAndSettle();
      await tester.tap(find.text(name).last);
      await tester.pumpAndSettle();
    }

    await choose('APP');
    expect(entry('Entry 39').hitTestable(), findsOneWidget);
    await choose('All Projects');
    expect(top(tester, text), moreOrLessEquals(at, epsilon: 1));
    await close(tester);
  });

  testWidgets('nothing moves or is read while the window is hidden', (
    tester,
  ) async {
    final rooms = LongRoom();
    await open(tester, rooms);
    final binding = tester.binding;
    binding
      ..handleAppLifecycleStateChanged(AppLifecycleState.inactive)
      ..handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    await tester.pump();
    arrive(rooms, 40, 70);
    await rest(tester);
    expect(rooms.readUpTo, 40);
    binding
      ..handleAppLifecycleStateChanged(AppLifecycleState.inactive)
      ..handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await rest(tester);
    expect(entry('Entry 39').hitTestable(), findsOneWidget);
    expect(underLine(tester), inInclusiveRange(0, 40));
    expect(rooms.readUpTo, 40);
    await close(tester);
  });

  testWidgets('another tab over it counts as closed', (tester) async {
    final rooms = LongRoom();
    Widget tab(int index) => MaterialApp(
      home: IndexedStack(
        index: index,
        children: [rooms.panel(), const SizedBox.expand()],
      ),
    );
    await tester.pumpWidget(tab(0));
    await settle(tester);
    await tester.pumpWidget(tab(1));
    await settle(tester);
    arrive(rooms, 40, 70);
    await rest(tester);
    expect(rooms.readUpTo, 40);
    await tester.pumpWidget(tab(0));
    await rest(tester);
    expect(entry('Entry 39').hitTestable(), findsOneWidget);
    expect(underLine(tester), inInclusiveRange(0, 40));
    await close(tester);
  });
}
