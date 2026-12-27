import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_chat_flow_test.dart' hide main;

const _action = '11111111-1111-4111-8111-111111111111';

/// A finished turn in which the Agent sent an instruction, and a later one.
Host _instructed({required String status}) {
  final host = Host()
    ..events.add({'kind': 'userPrompt', 'text': 'Tell the worker'})
    ..events.add({
      'kind': 'managementActionResult',
      'actionId': _action,
      'status': status,
    })
    ..say('I told it.')
    ..end()
    ..events.add({'kind': 'userPrompt', 'text': 'And now?'})
    ..say('It is on it.')
    ..end();
  host.live['actions'] = [
    {
      'actionId': _action,
      'turnId': 'turn-0',
      'status': status,
      'action': {
        'kind': 'agentMessage',
        'text': 'Run the tests',
        'target': {
          'workspace': {'name': 'Fixture', 'path': 'fixture'},
          'sessionId': 'pty',
          'tabId': 'tab',
          'sessionInstanceId': 42,
          'provider': 'codex',
          'conversationId': 'activation',
          'stateStartedAt': '2026-12-10T09:00:00Z',
        },
      },
    },
  ];
  return host;
}

final _line = find.byKey(const ValueKey('management-action-$_action'));

void main() {
  testWidgets('a finished action stays where it happened', (tester) async {
    final host = _instructed(status: 'delivered');
    await tester.pumpWidget(chat(host));
    await wait(tester);
    expect(_line, findsOneWidget);
    final top = tester.getTopLeft(_line).dy;
    expect(top, lessThan(tester.getTopLeft(find.text('And now?')).dy));
    // Nothing of it is left at the bottom.
    expect(find.text('Run the tests'), findsNothing);
    await tester.tap(_line);
    await wait(tester);
    expect(find.textContaining('Run the tests'), findsWidgets);
    expect(
      tester.getTopLeft(find.textContaining('Run the tests').first).dy,
      greaterThan(tester.getTopLeft(_line).dy),
    );
    await tester.tap(_line);
    await wait(tester);
    expect(find.text('Run the tests'), findsNothing);
    await close(tester);
  });

  testWidgets('on a phone a finished action is one line of the conversation', (
    tester,
  ) async {
    final host = _instructed(status: 'delivered');
    await tester.pumpWidget(chat(host, phone: true, width: 400));
    await wait(tester);
    expect(_line, findsOneWidget);
    expect(
      tester.getTopLeft(_line).dy,
      lessThan(tester.getTopLeft(find.text('And now?')).dy),
    );
    expect(find.text('Run the tests'), findsNothing);
    await close(tester);
  });

  testWidgets('an action that waits for approval stays in reach', (
    tester,
  ) async {
    final host = _instructed(status: 'pendingApproval');
    host.live['pendingApprovals'] = 1;
    await tester.pumpWidget(chat(host));
    await wait(tester);
    // Above the message field, however long the conversation is.
    final approve = find.widgetWithText(FilledButton, 'Approve');
    await tester.ensureVisible(approve);
    await wait(tester);
    expect(approve.hitTestable(), findsOneWidget);
    expect(
      tester.getBottomLeft(approve).dy,
      lessThan(tester.getTopLeft(input).dy),
    );
    await close(tester);
  });

  testWidgets('a page of one chat lists the others and hands them over', (
    tester,
  ) async {
    const other = '22222222-2222-4222-8222-222222222222';
    final host = Host();
    host.answers['sessions'] = (_) {
      final record = managementJson(host.view['record']);
      return {
        'items': [
          host.view,
          {
            ...host.view,
            'record': {...record, 'id': other, 'title': 'Reviewer'},
          },
        ],
      };
    };
    final chosen = <(String?, String)>[];
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 900,
            height: 560,
            child: ManagementAgentPanel(
              client: host.client,
              memory: host.memory,
              onlySessionId: id,
              page: true,
              expanded: true,
              onChoose: (id, title) => chosen.add((id, title)),
              onClose: () {},
            ),
          ),
        ),
      ),
    );
    await wait(tester);
    await tester.tap(find.text('Reviewer'));
    await wait(tester);
    expect(chosen, [(other, 'Reviewer')]);
    // This page keeps its own conversation; the owner puts up the other one.
    expect(input, findsOneWidget);
    await close(tester);
  });

  test('only the Bot the Host names is the lead', () {
    ManagementBots of(String? lead) => ManagementBots.fromJson({
      'revision': 1,
      'bots': <Object?>[],
      'schedules': <Object?>[],
      'leadBotId': ?lead,
    });
    expect(of(_action).leadId, _action);
    expect(of(null).leadId, isNull);
  });
}
