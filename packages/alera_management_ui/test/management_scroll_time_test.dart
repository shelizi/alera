import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_chat_find.dart';
import 'package:alera_management_ui/src/management_chat_stamp.dart';
import 'package:alera_management_ui/src/management_end_viewport.dart';
import 'package:alera_management_ui/src/management_localizations.dart';
import 'package:alera_management_ui/src/management_scroll_time.dart';
import 'package:alera_management_ui/src/management_transcript_scroll.dart';
import 'package:alera_management_ui/src/management_transcript_view.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

final label = find.byKey(const Key('management-scroll-time'));

bool shows(WidgetTester tester) =>
    label.evaluate().isNotEmpty &&
    tester
            .widget<AnimatedOpacity>(
              find.ancestor(of: label, matching: find.byType(AnimatedOpacity)),
            )
            .opacity ==
        1;

class Chat {
  var follows = true;
  var rows = 40;
  late final scroll = ManagementTranscriptScroll(
    followsEnd: () => follows,
    saveFollowsEnd: (value) => follows = value,
    saveOffset: (_) {},
    railKeyOf: (_) => null,
  );

  Widget view(double width, {String? task, String? project}) {
    scroll.rowKeys = [for (var i = 0; i < rows; i++) '$i'];
    return MaterialApp(
      home: Scaffold(
        body: Center(
          child: SizedBox(
            width: width,
            height: 500,
            child: ManagementTranscriptView(
              scroll: scroll,
              id: 'test',
              hasOlder: false,
              stampOf: (_) =>
                  (at: DateTime.now(), task: task, project: project),
              older: SliverChildBuilderDelegate((_, _) => null, childCount: 0),
              newer: SliverChildBuilderDelegate(
                (context, index) => ManagementRowAnchor(
                  id: '$index',
                  anchors: scroll.anchors,
                  marked: false,
                  child: SizedBox(height: 80, child: Text('Row $index')),
                ),
                childCount: rows,
              ),
            ),
          ),
        ),
      ),
    );
  }
}

Future<void> open(WidgetTester tester, Chat chat, Widget view) async {
  addTearDown(chat.scroll.dispose);
  await tester.pumpWidget(view);
  chat.scroll.jumpToLatest();
  await tester.pumpAndSettle();
}

Future<void> wheel(WidgetTester tester) async {
  await tester.sendEventToBinding(
    PointerScrollEvent(
      position: tester.getCenter(find.byType(ManagementChatScrollView)),
      scrollDelta: const Offset(0, -300),
    ),
  );
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 200));
}

void main() {
  testWidgets('the words say today, yesterday or the date', (tester) async {
    late BuildContext context;
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (built) {
            context = built;
            return const SizedBox();
          },
        ),
      ),
    );
    final now = DateTime(2027, 3, 10, 12);
    String words(DateTime at) => managementStampTime(context, at, now: now);
    final time = words(DateTime(2027, 3, 10, 9, 5));
    expect(time, contains('9:05'));
    expect(words(DateTime(2027, 3, 9, 9, 5)), 'Yesterday $time');
    expect(
      words(DateTime(2027, 3, 1, 9, 5)),
      allOf(contains('Mar'), endsWith(time)),
    );
    expect(words(DateTime(2026, 12, 20, 9, 5)), contains('2026'));
    expect(
      managementTranslate(const Locale('zh', 'TW'), 'Yesterday {time}', {
        'time': time,
      }),
      '昨天 $time',
    );
  });

  testWidgets('it shows while the reader scrolls and leaves after', (
    tester,
  ) async {
    final chat = Chat();
    await open(tester, chat, chat.view(700, task: 'Fix', project: 'alera'));
    expect(shows(tester), isFalse);
    await wheel(tester);
    expect(shows(tester), isTrue);
    expect(find.text('Fix · alera'), findsOneWidget);
    await tester.pump(ManagementScrollTime.linger);
    await tester.pumpAndSettle();
    expect(shows(tester), isFalse);
  });

  testWidgets('it stays while a finger holds still', (tester) async {
    final chat = Chat();
    await open(tester, chat, chat.view(390));
    final finger = await tester.startGesture(
      tester.getCenter(find.byType(ManagementChatScrollView)),
    );
    await finger.moveBy(const Offset(0, 100));
    await finger.moveBy(const Offset(0, 100));
    await tester.pump();
    await tester.pump(const Duration(seconds: 3));
    expect(shows(tester), isTrue);
    await finger.up();
    await tester.pumpAndSettle();
    await tester.pump(ManagementScrollTime.linger);
    await tester.pumpAndSettle();
    expect(shows(tester), isFalse);
  });

  testWidgets('without a task, or without room, there is only the time', (
    tester,
  ) async {
    for (final (width, task) in [(700.0, null), (390.0, 'Fix')]) {
      final chat = Chat();
      await tester.pumpWidget(const SizedBox());
      await open(tester, chat, chat.view(width, task: task));
      await wheel(tester);
      expect(shows(tester), isTrue);
      expect(
        find.descendant(of: label, matching: find.byType(Text)),
        findsOneWidget,
      );
      await tester.pump(ManagementScrollTime.linger);
    }
  });

  test('a reply without a time gives none, and status lines are skipped', () {
    final at = DateTime(2027);
    expect(managementChatStamp(const []), isNull);
    expect(
      managementChatStamp(const [ManagementMessage('status', 'Done')]),
      isNull,
    );
    expect(
      managementChatStamp([
        const ManagementMessage('assistant', 'old'),
        ManagementMessage('assistant', 'new', at: at),
      ])?.at,
      isNull,
    );
    expect(
      managementChatStamp([
        const ManagementMessage('status', 'Done'),
        ManagementMessage('user', 'Hi', at: at),
      ])?.at,
      at,
    );
  });

  testWidgets('following new rows and jumps show nothing', (tester) async {
    final chat = Chat();
    await open(tester, chat, chat.view(700));
    chat.rows = 45;
    await tester.pumpWidget(chat.view(700));
    await tester.pumpAndSettle();
    expect(shows(tester), isFalse);
    chat.follows = false;
    chat.scroll.controller.jumpTo(100);
    await tester.pumpAndSettle();
    expect(shows(tester), isFalse);
  });
}
