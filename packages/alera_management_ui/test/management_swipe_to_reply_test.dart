import 'package:alera_management_ui/src/management_end_viewport.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' show Rooms, close, input, settle;

final replying = find.textContaining('↪');
const far = Offset(-90, 0);
final android = TargetPlatformVariant.only(TargetPlatform.android);

Finder words(String text) => find.textContaining(text, findRichText: true);

Future<Rooms> open(WidgetTester tester, List<String> reports) async {
  final rooms = Rooms()..host.memory.selectedRoom = '';
  reports.forEach(rooms.report);
  // A report card leads with its title here, and its words begin lower.
  tester.view
    ..physicalSize = const Size(800, 720)
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    rooms.panel(expanded: false, phone: true, height: 720),
  );
  await settle(tester);
  return rooms;
}

/// As a finger does it, in many small steps.
Future<void> swipe(WidgetTester tester, Offset from, Offset by) async {
  await tester.timedDragFrom(from, by, const Duration(milliseconds: 200));
  await tester.pumpAndSettle();
}

void main() {
  for (final (what, text, at) in [
    ('plain words', 'Only words', 'Only words'),
    ('marked words', 'It is **done** now', 'done'),
    ('a list', '- first\n- second', 'second'),
    ('a link', 'See [the log](https://example.com)', 'the log'),
    ('short code', '```\nshort()\n```', 'short()'),
  ]) {
    testWidgets('a finger on $what answers', (tester) async {
      await open(tester, [text]);
      final start = tester.getCenter(words(at).first);
      await swipe(tester, start, const Offset(-40, 0));
      expect(replying, findsNothing);
      await swipe(tester, start, const Offset(90, 0));
      expect(replying, findsNothing);
      await swipe(tester, start, far);
      expect(replying, findsOneWidget);
      expect(tester.widget<TextField>(input).controller!.text, '@Codex ');
      // It is back in its place.
      expect(tester.getCenter(words(at).first).dx, start.dx);
      await close(tester);
    }, variant: android);
  }

  for (final (what, text) in [
    ('code', '```\nstart ${'word ' * 60}\n```'),
    ('a table', '| start | b | c |\n|---|---|---|\n| one | two | three |'),
  ]) {
    testWidgets('$what that is too wide scrolls to the side instead', (
      tester,
    ) async {
      await open(tester, [text]);
      final start = words('start').first;
      final before = tester.getTopLeft(start).dx;
      final from = Offset(150, tester.getTopLeft(start).dy + 8);
      await swipe(tester, from, far);
      expect(tester.getTopLeft(start).dx, lessThan(before - 40));
      expect(replying, findsNothing);
      await swipe(tester, from, const Offset(200, 0));
      expect(tester.getTopLeft(start).dx, before);
      await close(tester);
    }, variant: android);
  }

  testWidgets('a finger that goes up or down scrolls', (tester) async {
    await open(tester, [for (var i = 0; i < 30; i++) 'Report $i']);
    final list = find.byType(ManagementChatScrollView);
    final place = tester.state<ScrollableState>(
      find.descendant(of: list, matching: find.byType(Scrollable)).first,
    );
    final end = place.position.pixels;
    // Turning to the side afterwards does not answer.
    final finger = await tester.startGesture(tester.getCenter(list));
    for (var i = 0; i < 10; i++) {
      await finger.moveBy(const Offset(-3, 12));
      await tester.pump(const Duration(milliseconds: 16));
    }
    for (var i = 0; i < 10; i++) {
      await finger.moveBy(const Offset(-15, 0));
      await tester.pump(const Duration(milliseconds: 16));
    }
    await finger.up();
    await tester.pumpAndSettle();
    expect(place.position.pixels, lessThan(end - 60));
    expect(replying, findsNothing);
    await close(tester);
  }, variant: android);

  testWidgets('a long press opens the menu and answers nothing', (
    tester,
  ) async {
    await open(tester, ['Some words']);
    final finger = await tester.startGesture(
      tester.getCenter(words('Some words')),
    );
    await tester.pump(const Duration(milliseconds: 600));
    for (var i = 0; i < 10; i++) {
      await finger.moveBy(const Offset(-12, 0));
      await tester.pump(const Duration(milliseconds: 16));
    }
    await finger.up();
    await tester.pumpAndSettle();
    expect(find.text('Select Text'), findsOneWidget);
    expect(replying, findsNothing);
    await tester.tap(find.text('Select Text'));
    await tester.pumpAndSettle();
    expect(find.widgetWithText(SelectableText, 'Some words'), findsOneWidget);
    await close(tester);
  }, variant: android);

  testWidgets('a touch the system takes over answers nothing', (tester) async {
    await open(tester, ['Some words']);
    final at = tester.getCenter(words('Some words'));
    final finger = await tester.startGesture(at);
    for (var i = 0; i < 10; i++) {
      await finger.moveBy(const Offset(-10, 0));
      await tester.pump(const Duration(milliseconds: 16));
    }
    expect(tester.getCenter(words('Some words')).dx, lessThan(at.dx - 50));
    await finger.cancel();
    await tester.pumpAndSettle();
    expect(replying, findsNothing);
    expect(tester.getCenter(words('Some words')).dx, at.dx);
    await close(tester);
  }, variant: android);
}
