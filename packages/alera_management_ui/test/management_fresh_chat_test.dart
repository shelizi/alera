import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_room_lead_test.dart' show withLead;
import 'management_rooms_test.dart' hide main;

Future<void> openRules(WidgetTester tester) async {
  final row = find.byKey(const Key('management-lead-rules'));
  await tester.ensureVisible(row);
  await settle(tester);
  await tester.tap(row);
  await settle(tester);
}

bool isRetire(Map<String, Object?> chosen) =>
    chosen['configId'] == 'freshChat.retireRule';

void main() {
  test('reads what a Host says about a new conversation of the lead', () {
    expect(ManagementFreshChat.fromJson(null), isNull);
    final fresh = ManagementFreshChat.fromJson({
      'mode': 'remind',
      'compactions': 20,
      'growthPercent': 150,
      'fillPercent': 85,
      'count': 20,
      'due': {'kind': 'compactions', 'value': 20},
      'approved': true,
      'waitsFor': ['notFull'],
      'blockedNow': <String>[],
    })!;
    expect(fresh.dueKind, 'compactions');
    expect(fresh.approved, isTrue);
    expect(fresh.waitsFor, ['notFull']);
  });

  testWidgets('the card says what agreeing does and rules can be disabled', (
    tester,
  ) async {
    final rooms = withLead();
    rooms.leadSettings = {
      ...rooms.leadSettings!,
      'freshChat': {
        'mode': 'remind',
        'compactions': 20,
        'growthPercent': 150,
        'fillPercent': 85,
        'count': 20,
        'due': {'kind': 'compactions', 'value': 20},
        'rules': [
          {
            'id': 'rule-1',
            'topic': 'Pushing',
            'text': 'Ask before pushing.',
            'sourceMessageId': 'message-1',
            'createdAt': '2026-12-31T00:00:00Z',
          },
        ],
      },
    };
    rooms.host.memory.selectedRoom = '';
    await tester.pumpWidget(rooms.panel(expanded: true, providers: ['claude']));
    await settle(tester);

    expect(find.textContaining('not right away'), findsOneWidget);
    await tester.tap(find.byKey(const Key('management-fresh-chat-fold')));
    await settle(tester);
    expect(find.byKey(const Key('management-fresh-chat-agree')), findsNothing);

    await tester.tap(find.byKey(const Key('management-room-lead')));
    await settle(tester);
    await openRules(tester);
    // A closed row offers nothing to press by mistake.
    final disable = find.byKey(const Key('management-lead-rule-off-rule-1'));
    expect(disable, findsNothing);
    await tester.tap(find.byKey(const Key('management-lead-rule-rule-1')));
    await settle(tester);
    await tester.tap(disable);
    await settle(tester);
    expect(rooms.chosen.where(isRetire), isEmpty);
    await tester.tap(find.byKey(const Key('management-lead-rule-off-confirm')));
    await settle(tester);
    expect(rooms.chosen.last['configId'], 'freshChat.retireRule');
    expect(rooms.chosen.last['value'], 'rule-1');
  });

  testWidgets('unsaved switches are said before a source message is opened', (
    tester,
  ) async {
    final rooms = withLead();
    rooms.leadSettings = {
      ...rooms.leadSettings!,
      'freshChat': {
        'mode': 'remind',
        'rules': [
          {
            'id': 'rule-1',
            'topic': 'Pushing',
            'text': 'Ask before pushing.',
            'sourceMessageId': 'message-1',
            'createdAt': '2026-12-31T00:00:00Z',
          },
        ],
      },
    };
    rooms.host.memory.selectedRoom = '';
    await tester.pumpWidget(rooms.panel(expanded: true, providers: ['claude']));
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-room-lead')));
    await settle(tester);
    final asks = find.byKey(const Key('management-lead-asks'));
    await tester.ensureVisible(asks);
    await tester.tap(asks);
    await settle(tester);
    await openRules(tester);
    await tester.tap(find.byKey(const Key('management-lead-rule-rule-1')));
    await settle(tester);
    final source = find.byKey(const Key('management-lead-rule-source-rule-1'));
    await tester.tap(source);
    await settle(tester);

    expect(
      find.text('Save or cancel your changes before you open the message.'),
      findsOneWidget,
    );
    await tester.tap(find.byKey(const Key('management-rules-back')));
    await settle(tester);
    expect(asks, findsOneWidget);
  });

  testWidgets('rules are found by name or content, one open at a time', (
    tester,
  ) async {
    final rooms = withLead();
    rooms.leadSettings = {
      ...rooms.leadSettings!,
      'freshChat': {
        'mode': 'remind',
        'rules': [
          {'id': 'rule-1', 'topic': 'Pushing', 'text': 'Ask before pushing.'},
          {'id': 'rule-2', 'topic': 'Tests', 'text': 'Run them on merge.'},
        ],
      },
    };
    rooms.host.memory.selectedRoom = '';
    await tester.pumpWidget(rooms.panel(expanded: true, providers: ['claude']));
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-room-lead')));
    await settle(tester);
    expect(find.text('2 in Force'), findsOneWidget);
    await openRules(tester);

    final first = find.byKey(const Key('management-lead-rule-rule-1'));
    final second = find.byKey(const Key('management-lead-rule-rule-2'));
    await tester.tap(first);
    await settle(tester);
    await tester.tap(second);
    await settle(tester);
    expect(find.byType(SelectableText), findsOneWidget);

    await tester.enterText(
      find.byKey(const Key('management-rules-search')),
      'merge',
    );
    await settle(tester);
    expect(first, findsNothing);
    expect(second, findsOneWidget);
  });
}
