import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_turn_status.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('schedule model preserves group chat delivery and countdown fields', () {
    const id = '00000000-0000-4000-8000-000000000010';
    const botId = '00000000-0000-4000-8000-000000000001';
    final parsed = ManagementBotSchedule.fromJson({
      'id': id,
      'botId': botId,
      'name': 'Check deploy',
      'prompt': 'Verify rollout',
      'enabled': true,
      'deliverToGroupChat': true,
      'countdownSeconds': 900,
      'schedule': {
        'oneTime': {'at': '2026-12-30T10:00:00Z', 'timezone': 'UTC'},
      },
    });
    expect(parsed.deliverToGroupChat, isTrue);
    expect(parsed.countdownSeconds, 900);
    final req = parsed.toRequest();
    expect(req['deliverToGroupChat'], isTrue);
    expect(req['countdownSeconds'], 900);
  });

  test('room state parses new and legacy lead todo fields', () {
    final state = ManagementRoomState.fromJson({
      'features': ['todos'],
      'todos': [
        {
          'id': 'todo-1',
          'order': 0,
          'content': 'Wait for tests\nKeep the full old details',
          'status': 'pending',
          'waitForAssignmentId': 'work-1',
          'waitTitle': 'Run suite',
          'waitState': 'running',
        },
        {
          'id': 'todo-2',
          'order': 1,
          'title': 'Summarize findings',
          'details': 'Review the full report',
          'content': 'Summarize findings\nReview the full report',
          'status': 'completed',
        },
      ],
    });
    expect(state.features.contains('todos'), isTrue);
    expect(state.todos, hasLength(2));
    expect(state.todos.first.title, 'Wait for tests');
    expect(
      state.todos.first.details,
      'Wait for tests\nKeep the full old details',
    );
    expect(state.todos.first.isWaiting, isTrue);
    expect(state.todos.first.status.trayStatus, 'pending');
    expect(state.todos.last.title, 'Summarize findings');
    expect(state.todos.last.details, 'Review the full report');
    expect(state.todos.last.status.trayStatus, 'completed');
  });

  test('new todo RPC content remains the details when title is present', () {
    final todo = ManagementLeadTodo.fromJson({
      'id': 'todo-rpc',
      'order': 0,
      'title': 'Review result',
      'content': 'Check the summary and test notes',
      'status': 'pending',
    });
    expect(todo?.title, 'Review result');
    expect(todo?.details, 'Check the summary and test notes');
  });

  testWidgets('shared tray renders lead todo title and row actions', (
    tester,
  ) async {
    final events = <String>[];
    final semantics = tester.ensureSemantics();
    addTearDown(semantics.dispose);
    var expanded = false;
    await tester.pumpWidget(
      MaterialApp(
        home: StatefulBuilder(
          builder: (context, setState) => Scaffold(
            body: ManagementTasksTray(
              keyPrefix: 'todo-tray',
              title: 'Lead Todo {done}/{count}',
              open: true,
              onToggle: () => events.add('toggle'),
              tasks: const [
                (content: 'First title', status: 'pending'),
                (content: 'Second title', status: 'completed'),
              ],
              itemDetails: (index, _) =>
                  index == 0 ? 'First details\nFull explanation' : null,
              itemExpanded: (index, _) => index == 0 && expanded,
              onItemToggle: (index, _) {
                if (index == 0) setState(() => expanded = !expanded);
              },
              itemSubtitle: (index, _) =>
                  index == 0 ? 'Waiting for: Build' : null,
              itemTrailing: (index, _) => IconButton(
                key: Key('delete-$index'),
                onPressed: () => events.add('delete-$index'),
                icon: const Icon(Icons.delete_outline),
              ),
            ),
          ),
        ),
      ),
    );
    expect(find.text('Lead Todo 1/2'), findsOneWidget);
    expect(find.text('First title'), findsOneWidget);
    expect(find.text('First details\nFull explanation'), findsNothing);
    expect(find.text('Waiting for: Build'), findsNothing);
    expect(
      find.bySemanticsLabel('Show details for First title'),
      findsOneWidget,
    );
    expect(tester.widget<Text>(find.text('First title')).maxLines, 1);
    await tester.tap(find.byKey(const Key('todo-tray-item-0')));
    await tester.pump();
    expect(find.text('First details\nFull explanation'), findsOneWidget);
    expect(find.text('Waiting for: Build'), findsOneWidget);
    expect(
      find.bySemanticsLabel('Hide details for First title'),
      findsOneWidget,
    );
    await tester.tap(find.byKey(const Key('delete-0')));
    await tester.tap(find.byKey(const Key('todo-tray-toggle')));
    expect(events, ['delete-0', 'toggle']);
  });
}
