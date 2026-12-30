import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_management_ui/management_bots.dart';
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

  test('room state parses ordered lead todos separately from live plan', () {
    final state = ManagementRoomState.fromJson({
      'features': ['todos'],
      'todos': [
        {
          'id': 'todo-1',
          'order': 0,
          'content': 'Wait for tests',
          'status': 'pending',
          'waitForAssignmentId': 'work-1',
          'waitTitle': 'Run suite',
          'waitState': 'running',
        },
        {
          'id': 'todo-2',
          'order': 1,
          'content': 'Summarize findings',
          'status': 'completed',
        },
      ],
    });
    expect(state.features.contains('todos'), isTrue);
    expect(state.todos, hasLength(2));
    expect(state.todos.first.isWaiting, isTrue);
    expect(state.todos.first.status.trayStatus, 'pending');
    expect(state.todos.last.status.trayStatus, 'completed');
  });

  testWidgets('shared tray renders lead todo title and row actions', (
    tester,
  ) async {
    final events = <String>[];
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: ManagementTasksTray(
            keyPrefix: 'todo-tray',
            title: 'Lead Todo {done}/{count}',
            open: true,
            onToggle: () => events.add('toggle'),
            tasks: const [
              (content: 'First', status: 'pending'),
              (content: 'Second', status: 'completed'),
            ],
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
    );
    expect(find.text('Lead Todo 1/2'), findsOneWidget);
    expect(find.text('Waiting for: Build'), findsOneWidget);
    await tester.tap(find.byKey(const Key('delete-0')));
    await tester.tap(find.byKey(const Key('todo-tray-toggle')));
    expect(events, ['delete-0', 'toggle']);
  });
}
