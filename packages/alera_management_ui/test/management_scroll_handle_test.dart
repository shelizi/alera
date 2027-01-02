import 'package:alera_management_ui/src/management_chat_find.dart';
import 'package:alera_management_ui/src/management_scroll_handle.dart';
import 'package:alera_management_ui/src/management_transcript_scroll.dart';
import 'package:alera_management_ui/src/management_transcript_view.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

final _handle = find.byKey(const Key('management-scroll-handle'));
final _thumb = find.byKey(const Key('management-scroll-thumb'));

/// Rows of very different heights, split before row [split] as a chat is.
class _Chat {
  var follows = true;
  var first = 0;
  var last = 300;
  var split = 200;
  var nearStart = 0;
  var pressed = <int>[];
  var platform = TargetPlatform.android;
  double Function(int row) heightOf = height;
  late final scroll = ManagementTranscriptScroll(
    followsEnd: () => follows,
    saveFollowsEnd: (value) => follows = value,
    saveOffset: (_) {},
    railKeyOf: (_) => null,
  );

  static double height(int row) => 40 + (row.abs() * 97 % 13) * 55;

  Widget _row(int row) => ManagementRowAnchor(
    key: ValueKey('$row'),
    id: '$row',
    anchors: scroll.anchors,
    marked: false,
    child: SizedBox(
      height: heightOf(row),
      child: SizedBox.expand(
        child: TextButton(
          onPressed: () => pressed.add(row),
          child: Text('Row $row'),
        ),
      ),
    ),
  );

  Widget view() {
    scroll.rowKeys = [for (var row = first; row < last; row++) '$row'];
    return MaterialApp(
      theme: ThemeData(platform: platform),
      home: Scaffold(
        body: ManagementTranscriptView(
          scroll: scroll,
          id: 'test',
          hangsAtEnd: true,
          onNearStart: () => nearStart++,
          older: SliverChildBuilderDelegate(
            (_, index) => _row(split - 1 - index),
            childCount: split - first,
          ),
          newer: SliverChildBuilderDelegate(
            (_, index) => _row(split + index),
            childCount: last - split,
          ),
        ),
      ),
    );
  }

  /// The uppermost row in view and where it ends.
  (int, double) get top {
    final row = scroll.topRow!;
    return (int.parse(row.id), row.bottom);
  }
}

Future<_Chat> _open(WidgetTester tester, [void Function(_Chat)? set]) async {
  tester.view
    ..physicalSize = const Size(360, 800)
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  final chat = _Chat();
  set?.call(chat);
  addTearDown(chat.scroll.dispose);
  await tester.pumpWidget(chat.view());
  chat.scroll.jumpToLatest();
  await tester.pumpAndSettle();
  return chat;
}

/// A scroll of the reader, which makes the handle large.
Future<void> _wake(WidgetTester tester) async {
  await tester.drag(find.byType(Scrollable).first, const Offset(0, 60));
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 200));
}

void main() {
  testWidgets('a large handle is easy to reach, a thin one takes nothing', (
    tester,
  ) async {
    final chat = await _open(tester);
    expect(_handle, findsNothing);
    expect(tester.getSize(_thumb).width, 3);
    await tester.tapAt(const Offset(340, 790));
    await _wake(tester);
    final size = tester.getSize(_handle);
    expect(size.width, greaterThanOrEqualTo(44));
    expect(size.height, greaterThanOrEqualTo(ManagementScrollHandle.height));
    expect(tester.getSize(_thumb).width, 8);
    // A tap on the handle still reaches the button below it.
    chat.pressed.clear();
    await tester.tapAt(tester.getCenter(_handle));
    expect(chat.pressed, hasLength(1));
    await tester.pump(ManagementScrollHandle.linger);
    await tester.pumpAndSettle();
    expect(_handle, findsNothing);
  });

  testWidgets('a drag goes one way and holding still moves nothing', (
    tester,
  ) async {
    final chat = await _open(tester);
    await _wake(tester);
    final finger = await tester.startGesture(tester.getCenter(_handle));
    await finger.moveBy(const Offset(0, -20));
    await tester.pumpAndSettle();
    var above = chat.top.$1;
    for (var step = 0; step < 40; step++) {
      await finger.moveBy(const Offset(0, -20));
      await tester.pump();
      await tester.pump();
      final now = chat.top;
      expect(now.$1, lessThanOrEqualTo(above), reason: 'step $step');
      above = now.$1;
      await finger.moveBy(Offset.zero);
      await tester.pump(const Duration(milliseconds: 100));
      expect(chat.top, now, reason: 'held at step $step');
    }
    // Rows that arrive move nothing, and the start is not loaded yet.
    final held = chat.top;
    chat.last = 305;
    await tester.pumpWidget(chat.view());
    await tester.pumpAndSettle();
    expect(chat.top, held);
    await finger.moveBy(const Offset(0, -800));
    await tester.pumpAndSettle();
    expect(chat.top.$1, 0);
    expect(chat.nearStart, 0);
    await finger.up();
    await tester.pumpAndSettle();
    expect(chat.nearStart, 1);
    // Older rows come in above, and what is seen stays. Row 0 sits below the
    // 16px top padding, so row -1 fills that band ending at 16px while row 0
    // itself must not shift.
    final seen = chat.top;
    chat.first = -50;
    await tester.pumpWidget(chat.view());
    await tester.pumpAndSettle();
    expect(
      tester.getBottomRight(find.byKey(ValueKey('${seen.$1}'))).dy,
      seen.$2,
    );
    expect(chat.follows, isFalse);
  });

  testWidgets('a drag stops in the middle of a message, without jumps', (
    tester,
  ) async {
    // Among a few rows, one is three times as high as the view.
    final chat = await _open(tester, (chat) {
      chat
        ..last = 12
        ..split = 12
        ..heightOf = (row) => row == 5 ? 2400 : 60;
    });
    await _wake(tester);
    final finger = await tester.startGesture(tester.getCenter(_handle));
    // The slop of the drag, after which nothing has moved yet.
    await finger.moveBy(const Offset(0, -20));
    await tester.pumpAndSettle();
    final tall = find.byKey(const ValueKey('5'));
    final view = tester.getRect(find.byType(Scrollable).first);
    final track = view.height - ManagementScrollHandle.height;
    // How far each step of the same length moves the tall row.
    final moved = <double>[];
    final inside = <double>[];
    double? before;
    for (var step = 0; step < 120; step++) {
      await finger.moveBy(const Offset(0, -2));
      await tester.pump();
      if (tall.evaluate().isEmpty) {
        before = null;
        continue;
      }
      final top = tester.getTopLeft(tall).dy - view.top;
      if (before case final last?) moved.add(top - last);
      before = top;
      if (top < -800 && top > -1600) inside.add(top);
      await tester.pump(const Duration(milliseconds: 100));
      expect(tester.getTopLeft(tall).dy - view.top, top, reason: 'held $step');
    }
    expect(inside, isNotEmpty);
    // One way only, and never more than the tall row gives for one step.
    final most = 2400 * 12 / track * 2;
    for (final step in moved) {
      expect(step, inInclusiveRange(-0.5, most * 1.2));
    }
    // The same point shows the same place, and letting go keeps it.
    await finger.moveBy(const Offset(0, 120));
    await tester.pumpAndSettle();
    final seen = chat.top;
    await finger.moveBy(const Offset(0, -60));
    await tester.pumpAndSettle();
    await finger.moveBy(const Offset(0, 60));
    await tester.pumpAndSettle();
    expect(chat.top.$1, seen.$1);
    expect(chat.top.$2, moreOrLessEquals(seen.$2, epsilon: 0.5));
    await finger.up();
    await tester.pumpAndSettle();
    expect(chat.top.$2, moreOrLessEquals(seen.$2, epsilon: 0.5));
  });

  testWidgets('a press on the track turns a page on the desktop', (
    tester,
  ) async {
    final chat = await _open(tester, (chat) {
      chat.platform = TargetPlatform.windows;
    });
    final track = tester.getRect(
      find.byKey(const Key('management-scroll-track')),
    );
    final position = chat.scroll.position!;
    final end = position.pixels;
    await tester.tapAt(Offset(track.center.dx, track.top + 20));
    await tester.pumpAndSettle();
    expect(
      position.pixels,
      moreOrLessEquals(end - position.viewportDimension, epsilon: 1),
    );
    expect(chat.follows, isFalse);
    await tester.tapAt(Offset(track.center.dx, track.bottom - 2));
    await tester.pumpAndSettle();
    expect(position.pixels, moreOrLessEquals(end, epsilon: 1));
  });

  testWidgets('the end is followed again once the handle is let go there', (
    tester,
  ) async {
    final chat = await _open(tester);
    await _wake(tester);
    final finger = await tester.startGesture(tester.getCenter(_handle));
    await finger.moveBy(const Offset(0, -300));
    await tester.pumpAndSettle();
    expect(chat.follows, isFalse);
    await finger.moveBy(const Offset(0, 900));
    await tester.pumpAndSettle();
    await finger.up();
    await tester.pumpAndSettle();
    expect(chat.follows, isTrue);
    chat.last = 302;
    await tester.pumpWidget(chat.view());
    await tester.pumpAndSettle();
    expect(find.text('Row 301'), findsOneWidget);
  });
}
