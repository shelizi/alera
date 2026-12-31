import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_end_viewport.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_panel_test.dart';

/// Keeps what an app would write to its files.
class _Store implements ManagementPlaceStore {
  String? saved;
  @override
  Future<String?> load() async => saved;
  @override
  Future<void> save(String places) async => saved = places;
}

/// A chat with a Bot goes on at the message that was seen last. What came
/// while nobody looked is below it.
void main() {
  final line = find.byKey(const Key('management-chat-unread'));
  final newMessages = find.text('New Messages');
  Finder entry(int i) => find.textContaining('Entry $i ', findRichText: true);

  Fixture chat({int count = 60}) {
    final f = Fixture();
    void write(int from, int to) {
      for (var i = from; i < to; i++) {
        f.toolEvents.add({
          'kind': 'userPrompt',
          'text': 'Entry $i ${'\nmore' * (i % 4)}',
        });
      }
    }

    write(0, count);
    f.memory.selectedId = session;
    return f;
  }

  void arrive(Fixture f, int from, int to) {
    for (var i = from; i < to; i++) {
      f.toolEvents.add({
        'kind': 'userPrompt',
        'text': 'Entry $i ${'\nmore' * (i % 4)}',
      });
    }
  }

  Rect view(WidgetTester tester) =>
      tester.getRect(find.byType(ManagementChatScrollView).first);

  Future<void> rest(WidgetTester tester) async {
    for (var i = 0; i < 4; i++) {
      await tester.pump(const Duration(milliseconds: 700));
      await settle(tester);
    }
  }

  Future<void> open(WidgetTester tester, Fixture f) async {
    await tester.pumpWidget(panel(f, policy: access));
    await rest(tester);
  }

  (int, double) read(WidgetTester tester) {
    final area = view(tester);
    for (var i = 0; i < 200; i++) {
      if (entry(i).evaluate().isEmpty) continue;
      final rect = tester.getRect(entry(i).first);
      if (rect.top >= area.top + 20) return (i, rect.top);
    }
    throw StateError('nothing is shown');
  }

  void newBelow(WidgetTester tester, int last) {
    expect(entry(last).hitTestable(), findsOneWidget);
    expect(entry(last + 20).hitTestable(), findsNothing);
    expect(newMessages, findsOneWidget);
    expect(line, findsOneWidget);
    expect(
      tester.getTopLeft(line).dy,
      greaterThan(tester.getBottomLeft(entry(last)).dy),
    );
  }

  testWidgets('left at the end: the last seen message stays', (tester) async {
    final f = chat();
    await open(tester, f);
    expect(entry(59).hitTestable(), findsOneWidget);
    final at = tester.getTopLeft(entry(59)).dy;
    await disposePanel(tester);
    arrive(f, 60, 90);
    await open(tester, f);
    newBelow(tester, 59);
    expect(tester.getTopLeft(entry(59)).dy, moreOrLessEquals(at, epsilon: 1));

    // The button leads to the latest one, which is followed again.
    await tester.tap(newMessages);
    await rest(tester);
    expect(entry(89).hitTestable(), findsOneWidget);
    arrive(f, 90, 92);
    await rest(tester);
    expect(entry(91).hitTestable(), findsOneWidget);

    // Nothing new is no reason to stop following.
    await disposePanel(tester);
    await open(tester, f);
    expect(newMessages, findsNothing);
    arrive(f, 92, 94);
    await rest(tester);
    expect(entry(93).hitTestable(), findsOneWidget);
    await disposePanel(tester);
  });

  testWidgets('left further up: the same line is there again', (tester) async {
    final f = chat();
    await open(tester, f);
    await tester.drag(
      find.byType(ManagementChatScrollView).first,
      const Offset(0, 900),
    );
    await rest(tester);
    final (id, at) = read(tester);
    await disposePanel(tester);
    arrive(f, 60, 90);
    await open(tester, f);
    expect(tester.getTopLeft(entry(id).first).dy, closeTo(at, 1));
    expect(newMessages, findsOneWidget);
    await disposePanel(tester);
  });

  testWidgets('after a restart of the app it is found again', (tester) async {
    final (f, store) = (chat(), _Store());
    f.memory.places.keepIn(store);
    await open(tester, f);
    await tester.drag(
      find.byType(ManagementChatScrollView).first,
      const Offset(0, 900),
    );
    await rest(tester);
    final (id, at) = read(tester);
    await disposePanel(tester);
    await tester.pump(const Duration(seconds: 1));
    expect(store.saved, isNotNull);
    expect(store.saved, isNot(contains('Entry')));

    final next = Fixture()..toolEvents.addAll(f.toolEvents);
    next.memory
      ..selectedId = session
      ..places.keepIn(store);
    arrive(next, 60, 90);
    await open(tester, next);
    expect(tester.getTopLeft(entry(id).first).dy, closeTo(at, 1));
    await disposePanel(tester);
    await tester.pump(const Duration(seconds: 1));
  });

  testWidgets('in the background nothing moves', (tester) async {
    final f = chat();
    await open(tester, f);
    final at = tester.getTopLeft(entry(59)).dy;
    final binding = tester.binding;
    binding
      ..handleAppLifecycleStateChanged(AppLifecycleState.inactive)
      ..handleAppLifecycleStateChanged(AppLifecycleState.hidden);
    arrive(f, 60, 90);
    await rest(tester);
    binding
      ..handleAppLifecycleStateChanged(AppLifecycleState.inactive)
      ..handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await rest(tester);
    newBelow(tester, 59);
    expect(tester.getTopLeft(entry(59)).dy, moreOrLessEquals(at, epsilon: 1));
    await disposePanel(tester);
  });

  testWidgets('another tab over it counts as leaving', (tester) async {
    final f = chat();
    Widget tab(int index) => MaterialApp(
      home: IndexedStack(
        index: index,
        children: [
          panel(f, policy: access),
          const SizedBox.expand(),
        ],
      ),
    );
    await tester.pumpWidget(tab(0));
    await rest(tester);
    await tester.pumpWidget(tab(1));
    await settle(tester);
    arrive(f, 60, 90);
    await rest(tester);
    await tester.pumpWidget(tab(0));
    await rest(tester);
    newBelow(tester, 59);
    await disposePanel(tester);
  });

  // The editor box sends into this chat while another tab is in front of it.
  for (final up in [false, true]) {
    testWidgets(
      up
          ? 'an editor request leaves a reader further up alone'
          : 'an editor request is followed to its answer',
      (tester) async {
        final f = chat();
        Widget tab(int index) => MaterialApp(
          home: IndexedStack(
            index: index,
            children: [
              panel(f, policy: access),
              const SizedBox.expand(),
            ],
          ),
        );
        await tester.pumpWidget(tab(0));
        await rest(tester);
        if (up) {
          await tester.drag(
            find.byType(ManagementChatScrollView).first,
            const Offset(0, 900),
          );
          await rest(tester);
        }
        final before = up ? read(tester) : null;
        await tester.pumpWidget(tab(1));
        await settle(tester);
        f.toolEvents.add({
          'kind': 'userPrompt',
          'text': 'Change it, tagged alera-edit:1a2b3c4d',
        });
        f.toolEvents.add({
          'kind': 'update',
          'update': {
            'sessionUpdate': 'agent_message_chunk',
            'content': {
              'type': 'text',
              'text': '${'Step\n\n' * 30}Entry 90 done',
            },
          },
        });
        await rest(tester);
        await tester.pumpWidget(tab(0));
        await rest(tester);
        if (before case (final id, final at)?) {
          expect(tester.getTopLeft(entry(id).first).dy, closeTo(at, 1));
          expect(newMessages, findsOneWidget);
        } else {
          final end = find.textContaining('Entry 90 done', findRichText: true);
          expect(end.hitTestable(), findsOneWidget);
          expect(newMessages, findsNothing);
        }
        await disposePanel(tester);
      },
    );
  }

  testWidgets('a lost connection does not lead to the end', (tester) async {
    final f = chat();
    await open(tester, f);
    await tester.drag(
      find.byType(ManagementChatScrollView).first,
      const Offset(0, 900),
    );
    await rest(tester);
    final (id, at) = read(tester);
    await tester.pumpWidget(panel(f, policy: access, connected: false));
    await rest(tester);
    arrive(f, 60, 90);
    await open(tester, f);
    expect(tester.getTopLeft(entry(id).first).dy, closeTo(at, 1));
    await disposePanel(tester);
  });
}
