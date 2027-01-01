import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

void main() {
  testWidgets('a reply written again keeps what it answers, loaded or not', (
    tester,
  ) async {
    final rooms = Rooms()
      ..say('Hello there', id: 'one')
      ..host.memory.selectedRoom = '';
    rooms.host.memory.roomOutgoing.add(
      ManagementRoomOutgoing(
        id: 'reply',
        text: 'answer',
        projectId: 'app',
        replyTo: 'not-loaded',
        quote: (author: 'Scout', text: 'old words'),
        sentAt: DateTime(2027),
      )..waiting = true,
    );
    await tester.pumpWidget(rooms.panel(connected: false));
    await settle(tester);
    await tester.tap(find.widgetWithText(TextButton, 'Edit'));
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-room-send')));
    await settle(tester);
    final kept = rooms.host.memory.roomOutgoing.single;
    expect(kept.replyTo, 'not-loaded');
    expect(kept.quote?.author, 'Scout');
    expect(kept.quote?.text, 'old words');

    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    expect(rooms.posted.single['replyTo'], 'not-loaded');
    await close(tester);
  });
}
