import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

/// Work the lead gave to another Bot, which has no Terminal.
class BotWork extends Rooms {
  BotWork({List<String> features = const ['board', 'close', 'stopWork']}) {
    state = 'running';
    extra = {'features': features};
    host.answers['roomBoard'] = (_) => {'assignments': work};
    host.answers['stopAssignment'] = (request) {
      stopped.add(request);
      state = 'stopped';
      changes.add(null);
      return <String, Object?>{};
    };
    say(
      'Read the open issues',
      more: {
        'author': 'bot',
        'authorId': 'lead',
        'authorName': 'Lead',
        'assignmentId': worker,
        'target': {'kind': 'assignment', 'id': worker, 'name': 'Scout'},
        'delivery': 'delivered',
      },
    );
  }
  final stopped = <ManagementJson>[];

  @override
  List<ManagementJson> get work => [
    {
      'id': worker,
      'title': 'Sort the issues',
      'botId': 'lead',
      'workerBotId': bot,
      'state': state,
      'projectId': '',
      'workspaceId': '',
      'workspaceName': '',
      'profileName': 'Scout',
      'agentType': 'claude',
      'tabId': null,
      'canBeTold': true,
      'canClose': false,
      'canReopen': false,
      'activity': state == 'running'
          ? {'state': 'working', 'since': '2026-12-25T10:00:00Z'}
          : null,
    },
  ];
}

Future<void> _enter(WidgetTester tester, Rooms rooms) async {
  tester.view.physicalSize = const Size(1200, 800);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(rooms.panel());
  await settle(tester);
  await tester.tap(find.byKey(entrance));
  await settle(tester);
}

final _card = find.byKey(const ValueKey('management-room-card-$worker'));
Finder _button(String label) =>
    find.descendant(of: _card, matching: find.text(label));

void main() {
  testWidgets('a Bot at work has a card like an Agent, without a Terminal', (
    tester,
  ) async {
    final rooms = BotWork();
    await _enter(tester, rooms);
    await tester.tap(find.byKey(const Key('management-room-board')));
    await settle(tester);
    expect(_button('Sort the issues'), findsOneWidget);
    // Neither a project nor a worktree leaves a sign of its own behind.
    expect(_button('Scout'), findsOneWidget);
    expect(_button('Close'), findsNothing);
    expect(_button('Open'), findsOneWidget);
    await tester.tap(_button('Stop'));
    await settle(tester);
    await tester.pump(const Duration(seconds: 1));
    await settle(tester);
    expect(rooms.stopped.single['assignmentId'], worker);
    expect(_button('Stop'), findsNothing);
    expect(tester.takeException(), isNull);
    await close(tester);
  });

  testWidgets('work for a Bot waits for its turn', (tester) async {
    final rooms = BotWork();
    await _enter(tester, rooms);
    rooms.state = 'preparing';
    await tester.tap(find.byKey(const Key('management-room-board')));
    await settle(tester);
    expect(_button('Waiting for Its Turn'), findsOneWidget);
    expect(_button('Stop'), findsOneWidget);
    await close(tester);
  });

  testWidgets('a Bot at work is told more, but never interrupted for it', (
    tester,
  ) async {
    final rooms = BotWork();
    rooms.say(
      'Only those of this week',
      more: {
        'author': 'user',
        'authorName': 'You',
        'target': {'kind': 'assignment', 'id': worker, 'name': 'Scout'},
        'delivery': 'queued',
      },
    );
    await _enter(tester, rooms);
    expect(find.textContaining('Only those of this week'), findsOneWidget);
    expect(find.text('Send Now'), findsNothing);
    await tester.enterText(input, '@Sco');
    await settle(tester);
    expect(find.text('Bot · Sort the issues'), findsOneWidget);
    await close(tester);
  });
}
