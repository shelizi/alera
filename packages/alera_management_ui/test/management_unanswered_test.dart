import 'dart:typed_data';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_room_peek_test.dart' hide main;
import 'management_rooms_test.dart' hide main;

/// What the connections of the phone and the browser throw, once they are told
/// apart from a refusal. The error may come before the link shows as lost.
const _thrown = [
  'Mobile runtime client closed.',
  'Management request outcome requires verification',
  'Management session is not authorized on this connection',
  'The relay transport is not connected.',
];

Rooms _rooms() => Rooms()
  ..say('Hello there', id: 'one')
  ..unread = 0
  ..host.memory.selectedRoom = '';

Future<void> _write(WidgetTester tester, String text) async {
  await tester.enterText(input, text);
  await settle(tester);
  await tester.tap(find.byKey(const Key('management-room-send')));
  await settle(tester);
}

Future<void> _show(
  WidgetTester tester,
  Rooms rooms, {
  bool connected = true,
}) async {
  await tester.pumpWidget(rooms.panel(connected: connected));
  await settle(tester);
}

void main() {
  for (final said in _thrown) {
    testWidgets('a message without an answer leaves again: $said', (
      tester,
    ) async {
      final rooms = _rooms();
      await _show(tester, rooms);
      final answer = rooms.host.answers['postRoomMessage']!;
      final tried = <Object?>[];
      rooms.host.answers['postRoomMessage'] = (request) {
        tried.add(request['messageId']);
        throw ManagementUnanswered(said);
      };
      await _write(tester, 'on its way');
      expect(find.textContaining(said), findsNothing);
      expect(find.text('Retry'), findsNothing);
      rooms.host.answers['postRoomMessage'] = answer;
      await _show(tester, rooms, connected: false);
      await _show(tester, rooms);
      expect(rooms.posted.single['messageId'], tried.first);
      await close(tester);
    });
  }

  testWidgets('it is also sent again when the link never shows as lost', (
    tester,
  ) async {
    final rooms = _rooms();
    await _show(tester, rooms);
    final answer = rooms.host.answers['postRoomMessage']!;
    rooms.host.answers['postRoomMessage'] = (_) {
      rooms.host.answers['postRoomMessage'] = answer;
      throw ManagementUnanswered(_thrown.first);
    };
    await _write(tester, 'on its way');
    expect(rooms.posted, isEmpty);
    await tester.pump(const Duration(seconds: 3));
    await settle(tester);
    expect(rooms.posted.single['text'], 'on its way');
    await close(tester);
  });

  testWidgets('a file that could not be uploaded is tried again', (
    tester,
  ) async {
    final rooms = _rooms()
      ..extra = {
        'features': ['attachments'],
      };
    var uploads = 0;
    rooms.host.answers['uploadAttachment'] = (request) {
      if (++uploads == 1) throw ManagementUnanswered(_thrown.first);
      return {'name': request['name']};
    };
    rooms.host.memory.roomOutgoing.add(
      ManagementRoomOutgoing(
        id: 'with-file',
        text: 'look',
        projectId: 'app',
        target: (bot: true, id: bot, name: 'Scout'),
        attachments: [
          ManagementAttachment(name: 'a.txt', bytes: Uint8List.fromList([1])),
        ],
        sentAt: DateTime(2027),
      )..waiting = true,
    );
    await _show(tester, rooms, connected: false);
    await _show(tester, rooms);
    expect(find.text('Retry'), findsNothing);
    await tester.pump(const Duration(seconds: 3));
    await settle(tester);
    expect(rooms.posted.single['messageId'], 'with-file');
    await close(tester);
  });

  testWidgets('an answer without an answer is kept and sent once', (
    tester,
  ) async {
    final rooms = Cited()
      ..talk()
      ..unread = 0
      ..host.memory.selectedRoom = '';
    final answer = rooms.host.answers['answerRoomQuestion']!;
    final tried = <Object?>[];
    rooms.host.answers['answerRoomQuestion'] = (request) {
      tried.add(request['messageId']);
      rooms.host.answers['answerRoomQuestion'] = answer;
      throw ManagementUnanswered(_thrown[1]);
    };
    await _show(tester, rooms);
    await tester.tapOnText(find.textRange.ofSubstring('the database'));
    await tester.pumpAndSettle();
    await tester.tap(
      inPeek(find.byKey(const ValueKey('management-room-choice-0-0'))),
    );
    await settle(tester);
    await tester.tap(inPeek(find.text('Send Answer')));
    await settle(tester);
    expect(rooms.host.memory.roomAnswers, hasLength(1));
    expect(find.textContaining('requires verification'), findsNothing);
    await tester.pump(const Duration(seconds: 3));
    await tester.pumpAndSettle();
    expect(rooms.answered.single['messageId'], tried.single);
    expect(rooms.host.memory.roomAnswers, isEmpty);
    await close(tester);
  });
}
