import 'package:alera_management_ui/src/management_busy_motion.dart';
import 'package:alera_management_ui/src/management_room_todos.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

const _todoRows = [
  {
    'id': 'todo-1',
    'order': 0,
    'title': 'Run integration checks',
    'details': 'Review the complete suite output.',
    'content': 'Run integration checks',
    'status': 'completed',
  },
  {
    'id': 'todo-2',
    'order': 1,
    'title': 'Review the result',
    'details': '',
    'content': 'Review the result',
    'status': 'pending',
    'waitForAssignmentId': 'work-1',
    'waitTitle': 'Run integration checks',
    'waitState': 'running',
  },
];

class _Todos extends Rooms {
  _Todos() {
    extra = {
      'features': ['todos'],
      'todos': _todoRows,
    };
    host.answers['saveLeadTodo'] = (_) => {'items': extra['todos']};
    host.answers['deleteLeadTodo'] = (_) => {'items': extra['todos']};
  }
}

_Todos _workingTodos() => _Todos()
  ..host.memory.selectedRoom = ''
  ..extra = {
    'features': ['todos'],
    'todos': _todoRows,
    'workers': [
      {
        'id': 'waiting-1',
        'title': 'Answer the deployment question',
        'state': 'running',
        'projectId': 'app',
        'workspaceId': 'main',
        'workspaceName': 'main',
        'profileName': 'Claude Code',
        'tabId': 'waiting-tab',
        'activity': {'state': 'waiting', 'since': '2026-12-31T10:00:00Z'},
      },
      {
        // Not `worker`, which the messages bring along without an activity.
        'id': 'working-1',
        'title': 'Compile the app',
        'state': 'running',
        'projectId': 'app',
        'workspaceId': 'main',
        'workspaceName': 'main',
        'profileName': 'Codex',
        'tabId': 'working-tab',
        'activity': {'state': 'working', 'since': '2026-12-31T10:00:00Z'},
      },
    ],
  };

void main() {
  testWidgets('todos alone keep the working row and its progress', (
    tester,
  ) async {
    final rooms = _Todos()..host.memory.selectedRoom = '';
    await tester.pumpWidget(rooms.panel(expanded: false));
    await settle(tester);

    expect(find.byKey(const Key('management-room-working')), findsOneWidget);
    expect(find.text('Lead Todo 1/2'), findsOneWidget);
    expect(find.byKey(const Key('management-room-todos-toggle')), findsNothing);

    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await settle(tester);
    expect(find.text('Run integration checks'), findsOneWidget);
    expect(find.text('Review the result'), findsOneWidget);
    expect(find.text('Review the complete suite output.'), findsNothing);
    await tester.tap(find.byKey(const Key('management-room-todos-item-0')));
    await settle(tester);
    expect(find.text('Review the complete suite output.'), findsOneWidget);
    await close(tester);
  });

  testWidgets('working and lead todos share one expandable row', (
    tester,
  ) async {
    final rooms = _workingTodos();
    await tester.pumpWidget(
      rooms.panel(phone: true, expanded: false, width: 360),
    );
    await settle(tester);

    expect(find.byKey(const Key('management-room-working')), findsOneWidget);
    expect(find.textContaining('To Confirm 1'), findsOneWidget);
    expect(
      find.byKey(const Key('management-room-working-working')),
      findsOneWidget,
    );
    expect(find.text('1/2'), findsOneWidget);
    expect(find.byType(ManagementBusyDots), findsNothing);
    expect(tester.takeException(), isNull);

    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await settle(tester);
    final list = find.byKey(const Key('management-room-working-list'));
    expect(list, findsOneWidget);
    final todoContent = find.descendant(
      of: list,
      matching: find.text('Run integration checks', skipOffstage: false),
      skipOffstage: false,
    );
    final waitingContent = find.descendant(
      of: list,
      matching: find.textContaining('Answer the deployment question'),
    );
    final workContent = find.descendant(
      of: list,
      matching: find.textContaining('Compile the app', skipOffstage: false),
      skipOffstage: false,
    );
    final laterTodo = find.descendant(
      of: list,
      matching: find.text('Review the result', skipOffstage: false),
      skipOffstage: false,
    );
    expect(
      tester.getTopLeft(waitingContent).dy,
      lessThan(tester.getTopLeft(workContent).dy),
    );
    expect(
      tester.getTopLeft(workContent).dy,
      lessThan(tester.getTopLeft(todoContent).dy),
    );
    expect(
      tester.getTopLeft(todoContent).dy,
      lessThan(tester.getTopLeft(laterTodo).dy),
    );

    // The list is low on a phone, so the todos are reached by scrolling.
    // A phone keeps the rarer actions in a menu.
    for (final action in ['up-todo-2', 'toggle-todo-1', 'delete-todo-2']) {
      if (!action.startsWith('toggle')) {
        final more = find.byKey(
          const Key('management-todo-more-todo-2'),
          skipOffstage: false,
        );
        await tester.ensureVisible(more);
        await settle(tester);
        await tester.tap(more);
        await settle(tester);
      }
      final button = find.byKey(
        Key('management-todo-$action'),
        skipOffstage: false,
      );
      await tester.ensureVisible(button);
      await settle(tester);
      await tester.tap(button);
      await settle(tester);
    }

    // A delete leaves only once it can no longer be undone.
    await tester.pump(managementTodoUndoTime);
    await settle(tester);
    final todoCalls = rooms.host.requests
        .where(
          (request) =>
              request.$1 == 'saveLeadTodo' || request.$1 == 'deleteLeadTodo',
        )
        .map((request) => request.$1)
        .toList();
    expect(todoCalls, ['saveLeadTodo', 'saveLeadTodo', 'deleteLeadTodo']);
    await close(tester);
  });

  for (final (phone, height) in const [(false, 28.0), (true, 48.0)]) {
    testWidgets('todo rows line up, ${phone ? 'for a finger' : 'compact'}', (
      tester,
    ) async {
      final rooms = _Todos()..host.memory.selectedRoom = '';
      await tester.pumpWidget(rooms.panel(phone: phone, expanded: false));
      await settle(tester);
      await tester.tap(find.byKey(const Key('management-room-working-all')));
      await settle(tester);

      final row = find.byKey(const Key('management-room-todos-item-0'));
      await tester.ensureVisible(row);
      await settle(tester);
      expect(tester.getSize(row).height, height);
      final sign = find.byTooltip('Completed');
      final button = find.byKey(const Key('management-todo-toggle-todo-1'));
      double middle(Finder one) => tester.getCenter(one).dy;
      expect(middle(sign), closeTo(middle(row), 1));
      expect(middle(button), closeTo(middle(row), 1));

      // Opened details grow downwards only.
      final top = middle(button) - tester.getTopLeft(row).dy;
      await tester.tap(row);
      await settle(tester);
      expect(middle(button) - tester.getTopLeft(row).dy, closeTo(top, 1));
      expect(middle(sign) - tester.getTopLeft(row).dy, closeTo(top, 1));
      await close(tester);
    });
  }

  for (final phone in [false, true]) {
    testWidgets(
      'a part of the line lists its kind alone, ${phone ? 'phone' : 'desktop'}',
      (tester) async {
        final rooms = _workingTodos();
        await tester.pumpWidget(
          rooms.panel(phone: phone, expanded: false, width: phone ? 360 : 800),
        );
        await settle(tester);
        const list = Key('management-room-working-list');
        const todo = Key('management-room-todos-item-0');
        Future<void> press(String name) async {
          final part = find.byKey(Key('management-room-working-$name'));
          await tester.tap(part);
          await settle(tester);
        }

        await press('todos');
        expect(find.byKey(todo), findsOneWidget);
        expect(find.textContaining('Compile the app'), findsNothing);
        await press('working');
        expect(find.textContaining('Compile the app'), findsWidgets);
        expect(find.byKey(todo, skipOffstage: false), findsNothing);
        await press('working');
        expect(find.byKey(list), findsNothing);

        await press('todos');
        await press('all');
        expect(
          find.byWidgetPredicate(
            (widget) => widget is Icon && widget.semanticLabel == 'Collapse',
          ),
          phone ? findsOneWidget : findsNothing,
        );
        expect(find.text('Collapse'), phone ? findsNothing : findsOneWidget);
        expect(find.byKey(todo, skipOffstage: false), findsOneWidget);
        await press('all');
        expect(find.byKey(list), findsNothing);
        expect(tester.takeException(), isNull);
        await close(tester);
      },
    );
  }

  for (final width in const [320.0, 360.0]) {
    testWidgets('a finger hits the todo actions at $width', (tester) async {
      // Tall enough for the open list above the composer.
      tester.view
        ..physicalSize = const Size(800, 1000)
        ..devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      final rooms = _Todos()..host.memory.selectedRoom = '';
      await tester.pumpWidget(
        rooms.panel(phone: true, expanded: false, width: width, height: 900),
      );
      await settle(tester);
      await tester.tap(find.byKey(const Key('management-room-working-all')));
      await settle(tester);

      for (final key in const ['toggle-todo-1', 'more-todo-1']) {
        expect(
          tester.getSize(find.byKey(Key('management-todo-$key'))),
          const Size(44, 44),
        );
      }
      final row = find.byKey(const Key('management-room-todos-item-0'));
      expect(tester.getSize(row).height, 48);
      expect(tester.getSize(row).width, greaterThan(150));
      expect(
        find.byKey(const Key('management-todo-delete-todo-1')),
        findsNothing,
      );
      expect(tester.takeException(), isNull);
      await close(tester);
    });
  }

  testWidgets('a mouse keeps the four small todo actions', (tester) async {
    final rooms = _Todos()..host.memory.selectedRoom = '';
    await tester.pumpWidget(rooms.panel(expanded: false));
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await settle(tester);

    for (final action in ['up', 'down', 'toggle', 'delete']) {
      expect(
        tester.getSize(find.byKey(Key('management-todo-$action-todo-1'))),
        const Size(24, 24),
      );
    }
    await close(tester);
  });

  testWidgets('a deleted todo comes back without anything sent', (
    tester,
  ) async {
    final rooms = _Todos()..host.memory.selectedRoom = '';
    await tester.pumpWidget(rooms.panel(expanded: false));
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await settle(tester);
    bool sent() =>
        rooms.host.requests.any((request) => request.$1 == 'deleteLeadTodo');

    await tester.tap(find.byKey(const Key('management-todo-delete-todo-1')));
    await tester.pump();
    expect(
      find.byKey(const Key('management-todo-toggle-todo-1')),
      findsNothing,
    );
    await tester.tap(find.byKey(const Key('management-todo-undo-todo-1')));
    await tester.pump(managementTodoUndoTime);
    await settle(tester);
    expect(
      find.byKey(const Key('management-todo-toggle-todo-1')),
      findsOneWidget,
    );
    expect(sent(), isFalse);

    // Closing the chat keeps what was deleted deleted.
    await tester.tap(find.byKey(const Key('management-todo-delete-todo-1')));
    await tester.pump();
    await close(tester);
    expect(sent(), isTrue);
  });

  testWidgets('the narrowest phone keeps the rest of the header in a menu', (
    tester,
  ) async {
    final rooms = _Todos()
      ..settings = false
      ..lead = bot
      ..host.memory.selectedRoom = '';
    await tester.pumpWidget(
      rooms.panel(phone: true, expanded: false, width: 320),
    );
    await settle(tester);

    // Nothing is filtered, so no filter takes a place.
    expect(find.text('All Projects'), findsNothing);
    expect(find.textContaining('Lead: '), findsNothing);
    final more = find.byKey(const Key('management-room-more'));
    expect(tester.getSize(more).height, greaterThanOrEqualTo(40));
    await tester.tap(more);
    await tester.pumpAndSettle();
    final name = tester.renderObject<RenderParagraph>(
      find.text('All Projects'),
    );
    expect(name.didExceedMaxLines, isFalse);
    expect(find.text('Lead: Scout'), findsOneWidget);
    expect(tester.takeException(), isNull);
    await close(tester);
  });

  testWidgets('a narrow phone keeps a project filter in sight', (tester) async {
    final rooms = _Todos()..host.memory.selectedRoom = 'app';
    await tester.pumpWidget(
      rooms.panel(phone: true, expanded: false, width: 360),
    );
    await settle(tester);

    final filter = find.byKey(const Key('management-room-project'));
    expect(filter, findsOneWidget);
    expect(tester.getSize(filter).height, greaterThanOrEqualTo(40));
    expect(tester.takeException(), isNull);
    await close(tester);
  });

  testWidgets('a finger hits the button of waiting work', (tester) async {
    final rooms = _workingTodos();
    await tester.pumpWidget(
      rooms.panel(
        phone: true,
        expanded: false,
        width: 360,
        openWorker: (_) async => true,
      ),
    );
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await settle(tester);

    final open = find
        .ancestor(of: find.text('Open'), matching: find.bySubtype<TextButton>())
        .first;
    expect(tester.getSize(open).height, greaterThanOrEqualTo(44));
    expect(tester.getSize(open).width, greaterThanOrEqualTo(44));
    await close(tester);
  });

  testWidgets('desktop working row keeps its animated dots', (tester) async {
    final rooms = _workingTodos();
    await tester.pumpWidget(rooms.panel(expanded: false));
    await settle(tester);
    expect(find.byType(ManagementBusyDots), findsOneWidget);
    await close(tester);
  });

  testWidgets('read-only expansion keeps details but hides todo actions', (
    tester,
  ) async {
    final rooms = _Todos()..host.memory.selectedRoom = '';
    await tester.pumpWidget(
      rooms.panel(phone: true, expanded: false, readOnly: true),
    );
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-room-todos-item-0')));
    await settle(tester);

    expect(find.text('Review the complete suite output.'), findsOneWidget);
    expect(
      find.byKey(const Key('management-todo-toggle-todo-1')),
      findsNothing,
    );
    expect(
      find.byKey(const Key('management-todo-delete-todo-1')),
      findsNothing,
    );
    await close(tester);
  });

  testWidgets('many todos scroll with the working list to the last item', (
    tester,
  ) async {
    final rooms = _Todos()..host.memory.selectedRoom = '';
    rooms.extra = {
      'features': ['todos'],
      'todos': [
        for (var index = 0; index < 40; index++)
          {
            'id': 'many-$index',
            'order': index,
            'title': 'Todo item $index',
            'details': 'Details for todo $index',
            'content': 'Todo item $index',
            'status': 'pending',
          },
      ],
    };
    await tester.pumpWidget(
      rooms.panel(phone: true, expanded: false, width: 360),
    );
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-room-working-all')));
    await settle(tester);
    final list = find.byKey(const Key('management-room-working-list'));
    final last = find.text('Todo item 39');
    await tester.scrollUntilVisible(
      last,
      120,
      scrollable: find.descendant(of: list, matching: find.byType(Scrollable)),
      maxScrolls: 20,
    );
    expect(last, findsOneWidget);
    await close(tester);
  });
}
