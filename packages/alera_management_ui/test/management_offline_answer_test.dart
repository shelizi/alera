import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_room_peek_test.dart' hide main;
import 'management_chat_flow_test.dart' show id;
import 'management_rooms_test.dart' hide main;

Finder _choice(Finder card) => find.descendant(
  of: card,
  matching: find.byKey(const ValueKey('management-room-choice-0-0')),
);
final _anywhere = find.byType(Scaffold);

Cited _asked() => Cited()
  ..talk()
  ..unread = 0
  ..host.memory.selectedRoom = '';

Future<void> _show(
  WidgetTester tester,
  Rooms rooms, {
  bool connected = true,
}) async {
  await tester.pumpWidget(rooms.panel(connected: connected));
  await settle(tester);
}

Future<void> _openPeek(WidgetTester tester) async {
  await tester.tapOnText(find.textRange.ofSubstring('the database'));
  await tester.pumpAndSettle();
}

Future<void> _tapIn(WidgetTester tester, String words) async {
  await tester.tap(inPeek(find.text(words)));
  await settle(tester);
}

void main() {
  testWidgets('a dialog opened offline sends once the link is back', (
    tester,
  ) async {
    final rooms = _asked();
    await _show(tester, rooms);
    await _show(tester, rooms, connected: false);
    await _openPeek(tester);
    await tester.tap(_choice(peek));
    await settle(tester);
    await _show(tester, rooms);
    await _tapIn(tester, 'Send Answer');
    expect(rooms.answered.single['choices'], [
      [0],
    ]);
    await close(tester);
  });

  testWidgets('what was chosen stays when the link goes, and the answer '
      'waits', (tester) async {
    final rooms = _asked();
    await _show(tester, rooms);
    await _openPeek(tester);
    await tester.tap(_choice(peek));
    await settle(tester);
    await _show(tester, rooms, connected: false);
    await _tapIn(tester, 'Send Answer');
    expect(rooms.answered, isEmpty);
    expect(inPeek(find.text('Waiting for Connection')), findsOneWidget);
    expect(rooms.host.memory.roomChoices('asked', 1).chosen.single, {0});

    await _show(tester, rooms);
    await tester.pumpAndSettle();
    expect(rooms.answered.single['questionId'], 'asked');
    expect(rooms.posted, isEmpty);
    expect(rooms.host.memory.roomAnswers, isEmpty);
    await close(tester);
  });

  testWidgets('a waiting answer to a question that ended is not sent', (
    tester,
  ) async {
    final rooms = _asked();
    await _show(tester, rooms);
    await _show(tester, rooms, connected: false);
    await _openPeek(tester);
    await tester.tap(_choice(peek));
    await settle(tester);
    await _tapIn(tester, 'Send Answer');
    final asked = rooms.messages.first;
    asked['question'] = {
      ...asked['question']! as Map<String, Object?>,
      'open': false,
      'ended': {'how': 'withdrawn'},
    };
    await _show(tester, rooms);
    await tester.pumpAndSettle();
    expect(rooms.answered, isEmpty);
    expect(rooms.host.memory.roomAnswers, isEmpty);
    expect(
      find.descendant(
        of: _anywhere,
        matching: find.text(
          'The question was withdrawn. Your answer was not sent.',
        ),
      ),
      findsOneWidget,
    );
    await close(tester);
  });

  testWidgets('it leaves from a chat that follows no group chat', (
    tester,
  ) async {
    final rooms = _asked();
    rooms.host.memory.roomAnswers['asked'] = (
      id: 'mine',
      questionId: 'asked',
      choices: [
        [0],
      ],
      own: [null],
    );
    Widget chat({required bool connected}) => MaterialApp(
      home: Scaffold(
        body: ManagementAgentPanel(
          client: rooms.host.client,
          memory: rooms.host.memory,
          onlySessionId: id,
          connected: connected,
          onClose: () {},
          platform: ManagementChatPlatform(roomChanges: rooms.changes.stream),
        ),
      ),
    );
    await tester.pumpWidget(chat(connected: false));
    await settle(tester);
    expect(rooms.answered, isEmpty);
    await tester.pumpWidget(chat(connected: true));
    await settle(tester);
    expect(rooms.answered.single['messageId'], 'mine');
    expect(rooms.host.memory.roomAnswers, isEmpty);
    await close(tester);
  });

  test('a waiting answer is there after a restart, with what was chosen', () {
    const ManagementWaitingAnswer answer = (
      id: 'a',
      questionId: 'asked',
      choices: [
        [1],
      ],
      own: [null],
    );
    final saved = managementEncodeWaiting('mine', const [], [answer]);
    expect(managementDecodeWaitingAnswers('other', saved), isEmpty);
    final restored = managementDecodeWaitingAnswers('mine', saved).single;
    expect(restored.id, 'a');
    final memory = ManagementSessionMemory();
    memory.roomAnswers['asked'] = restored;
    expect(memory.roomChoices('asked', 1).chosen.single, {1});
  });
}
