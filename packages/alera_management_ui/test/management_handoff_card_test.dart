import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_handoff_card.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

const _handoff = {
  'managementSessionId': 'plain-chat',
  'title': 'Slow start',
  'provider': 'claude',
  'projectName': 'App',
  'workspaceName': 'docs',
  'userWords': ['Why is it slow?', 'Give it to the lead'],
  'summary': 'The disk is slow.',
};

void main() {
  for (final phone in [false, true]) {
    testWidgets('a handed over conversation has a card, phone: $phone', (
      tester,
    ) async {
      final rooms = Rooms()
        ..unread = 0
        ..say(
          'Handed over to the lead: plain words for an older app',
          more: {
            'author': 'bot',
            'authorName': 'Slow start',
            'handoff': _handoff,
          },
        );
      await tester.pumpWidget(rooms.panel(phone: phone));
      await settle(tester);
      await tester.tap(find.byKey(entrance));
      await settle(tester);
      expect(find.byType(ManagementHandoffCard), findsOneWidget);
      expect(find.textContaining('plain words'), findsNothing);
      for (final words in [
        'Why is it slow?',
        'Give it to the lead',
        'Summary by the Agent, Not Verified',
        'The disk is slow.',
        'Claude Code · App · docs',
      ]) {
        expect(find.text(words), findsOneWidget, reason: words);
      }
      expect(tester.takeException(), isNull);
      await close(tester);
    });
  }

  testWidgets('its title opens the conversation, and long words are folded', (
    tester,
  ) async {
    final opened = <String>[];
    final handoff = ManagementRoomHandoff.fromJson({
      ..._handoff,
      'summary': List.filled(60, 'many words').join(' '),
    })!;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SingleChildScrollView(
            child: SizedBox(
              width: 280,
              child: ManagementHandoffCard(
                handoff: handoff,
                onOpen: opened.add,
              ),
            ),
          ),
        ),
      ),
    );
    await tester.tap(
      find.byKey(const ValueKey('management-handoff-plain-chat')),
    );
    expect(opened, ['plain-chat']);
    expect(find.text('Show More'), findsOneWidget);
    await tester.tap(find.text('Show More'));
    await tester.pump();
    expect(find.text('Show Less'), findsOneWidget);
  });

  test('anything else is not a handoff', () {
    expect(ManagementRoomHandoff.fromJson(null), isNull);
    expect(ManagementRoomHandoff.fromJson({'title': 'x'}), isNull);
  });
}
