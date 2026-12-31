import 'package:alera_management_ui/src/management_localizations.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

Map<String, Object?> _work(
  String id,
  String state, {
  String? activity,
  String? leadCheck,
}) => {
  'id': id,
  'title': 'Task $id',
  'state': state,
  'projectId': 'app',
  'workspaceId': 'main',
  'workspaceName': 'main',
  'profileName': 'Codex',
  'tabId': 'tab-$id',
  'leadCheck': ?leadCheck,
  if (state == 'reported') 'reportedAt': '2026-12-31T10:00:00Z',
  if (activity != null)
    'activity': {'state': activity, 'since': '2026-12-31T10:00:00Z'},
};

Rooms _rooms({
  int waiting = 1,
  int working = 5,
  List<String?> reports = const ['checking', null, 'open'],
  int todos = 9,
}) {
  final rooms = Rooms()
    ..host.memory.selectedRoom = ''
    ..extra = {
      'features': ['todos'],
      'todos': [
        for (var index = 0; index < todos; index++)
          {
            'id': 'todo-$index',
            'order': index,
            'title': 'Todo item $index',
            'details': '',
            'content': 'Todo item $index',
            'status': 'pending',
          },
      ],
      'workers': [
        for (var index = 0; index < waiting; index++)
          _work('waiting$index', 'running', activity: 'waiting'),
        for (var index = 0; index < working; index++)
          _work('working$index', 'running', activity: 'working'),
        for (final (index, check) in reports.indexed)
          _work('report$index', 'reported', leadCheck: check),
      ],
    };
  for (final index in Iterable<int>.generate(reports.length)) {
    rooms.say(
      'Done $index',
      more: {
        'author': 'worker',
        'authorId': 'report$index',
        'authorName': 'Codex',
        'event': 'reported',
        'assignmentId': 'report$index',
      },
    );
  }
  return rooms;
}

Finder _item(String kind) => find.byKey(Key('management-room-working-$kind'));
final _list = find.byKey(const Key('management-room-working-list'));
final _board = find.byKey(const Key('management-room-board'));

Future<void> _show(
  WidgetTester tester,
  Rooms rooms,
  double width, [
  Locale locale = const Locale('en'),
]) async {
  tester.view
    ..physicalSize = Size(width, 720)
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    ManagementLocaleScope(
      locale: locale,
      child: rooms.panel(
        phone: true,
        expanded: false,
        width: width,
        height: 720,
      ),
    ),
  );
  await settle(tester);
}

void main() {
  for (final width in const [320.0, 360.0]) {
    for (final locale in const [
      Locale('en'),
      Locale('zh', 'TW'),
      Locale('zh', 'CN'),
      Locale('ja'),
    ]) {
      testWidgets('one row holds every kind at $width in $locale', (
        tester,
      ) async {
        await _show(tester, _rooms(), width, locale);

        final shown = [
          for (final kind in const [
            'waiting',
            'working',
            'review',
            'todos',
            'all',
          ])
            tester.getRect(_item(kind)),
        ];
        for (final rect in shown) {
          expect(rect.height, greaterThanOrEqualTo(40));
          expect(rect.center.dy, closeTo(shown.first.center.dy, 1));
          expect(rect.right, lessThanOrEqualTo(width));
        }
        for (var index = 1; index < shown.length; index++) {
          expect(
            shown[index].left,
            greaterThanOrEqualTo(shown[index - 1].right - 0.5),
          );
        }
        // The test font makes a Latin letter twice as wide as it is.
        if (locale.languageCode != 'en') {
          final words = tester.renderObject<RenderParagraph>(
            find
                .descendant(
                  of: _item('waiting'),
                  matching: find.byType(RichText),
                )
                .last,
          );
          expect(words.didExceedMaxLines, isFalse);
        }
        expect(tester.takeException(), isNull);
        await close(tester);
      });
    }
  }

  testWidgets('each item lists its kind alone, under its full name', (
    tester,
  ) async {
    await _show(tester, _rooms(), 360);
    expect(_list, findsNothing);
    expect(_board, findsNothing);

    Future<void> press(String kind) async {
      await tester.tap(_item(kind));
      await settle(tester);
    }

    Finder listed(String words) => find.descendant(
      of: _list,
      matching: find.textContaining(words, skipOffstage: false),
      skipOffstage: false,
    );

    await press('working');
    expect(listed('Task working0'), findsOneWidget);
    expect(listed('Task waiting0'), findsNothing);
    expect(listed('Todo item'), findsNothing);
    expect(listed('Working'), findsWidgets);

    await press('review');
    expect(listed('Waiting for Review (3)'), findsOneWidget);
    expect(listed('The Lead Is Checking'), findsOneWidget);
    expect(listed('Waiting for the Lead to Check'), findsOneWidget);
    expect(listed('Not Checked Yet'), findsOneWidget);
    expect(listed('Task working0'), findsNothing);
    expect(listed('Todo item'), findsNothing);

    await press('waiting');
    expect(listed('Waiting for You (1)'), findsOneWidget);
    expect(listed('Task waiting0'), findsOneWidget);
    expect(listed('Task report'), findsNothing);

    await press('todos');
    expect(listed('Lead Todo 0/9'), findsOneWidget);
    expect(listed('Todo item 0'), findsOneWidget);
    expect(listed('Task '), findsNothing);
    await press('todos');
    expect(_list, findsNothing);
    expect(tester.takeException(), isNull);
    await close(tester);
  });

  testWidgets('items of icons and numbers are named in full', (tester) async {
    final semantics = tester.ensureSemantics();
    await _show(tester, _rooms(), 360, const Locale('zh', 'TW'));

    expect(find.text('5'), findsOneWidget);
    expect(find.text('3'), findsOneWidget);
    expect(find.text('0/9'), findsOneWidget);
    for (final (kind, name) in const [
      ('working', '5 個處理中'),
      ('review', '3 項待驗收'),
      ('todos', '組長待辦 0/9'),
    ]) {
      expect(
        find.descendant(of: _item(kind), matching: find.bySemanticsLabel(name)),
        findsOneWidget,
        reason: kind,
      );
    }
    semantics.dispose();
    await close(tester);
  });

  testWidgets('a count of nothing is not shown', (tester) async {
    await _show(
      tester,
      _rooms(waiting: 0, working: 2, reports: const [], todos: 0),
      360,
    );
    expect(_item('working'), findsOneWidget);
    expect(_item('waiting'), findsNothing);
    expect(_item('review'), findsNothing);
    expect(_item('todos'), findsNothing);
    await close(tester);
  });

  testWidgets('one thing alone says who does what', (tester) async {
    await _show(
      tester,
      _rooms(waiting: 0, working: 1, reports: const [], todos: 9),
      320,
    );
    expect(find.textContaining('Codex · Task working0'), findsOneWidget);
    expect(find.text('0/9'), findsOneWidget);
    expect(tester.takeException(), isNull);
    await close(tester);
  });

  // What is left of a phone with its keyboard open, upright and on its side.
  for (final (width, height) in const [(360.0, 400.0), (640.0, 390.0)]) {
    testWidgets('the open list shrinks to what is left of $width by $height', (
      tester,
    ) async {
      tester.view
        ..physicalSize = Size(width, 720)
        ..devicePixelRatio = 1
        ..viewInsets = const FakeViewPadding(bottom: 300);
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        _rooms().panel(
          phone: true,
          expanded: false,
          width: width,
          height: height,
        ),
      );
      await settle(tester);
      expect(tester.takeException(), isNull);
      for (final kind in const ['all', 'todos', 'review']) {
        await tester.tap(_item(kind));
        await settle(tester);
        expect(tester.takeException(), isNull, reason: kind);
        expect(tester.getSize(_list).height, greaterThan(0), reason: kind);
        expect(
          tester.getRect(_item('all')).top,
          greaterThanOrEqualTo(tester.getRect(_list).bottom - 1),
          reason: kind,
        );
        expect(
          tester.getRect(find.byKey(const Key('management-room-input'))).bottom,
          lessThanOrEqualTo(height),
          reason: kind,
        );
      }
      await close(tester);
    });
  }
}
