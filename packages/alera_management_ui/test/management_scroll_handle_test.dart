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
      height: height(row),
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
      theme: ThemeData(platform: TargetPlatform.android),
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

Future<_Chat> _open(WidgetTester tester) async {
  tester.view
    ..physicalSize = const Size(360, 800)
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  final chat = _Chat();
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
    // Older rows come in above, and what is seen stays.
    final seen = chat.top;
    chat.first = -50;
    await tester.pumpWidget(chat.view());
    await tester.pumpAndSettle();
    expect(chat.top, seen);
    expect(chat.follows, isFalse);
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
