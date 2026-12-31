import 'dart:async';

import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

void main() {
  testWidgets('a Host that stays slow is told below the messages', (
    tester,
  ) async {
    final rooms = Rooms()..say('Hello there', id: 'one');
    rooms.host.memory.selectedRoom = '';
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    final notice = find.text(
      'The Host is taking long to answer. Still trying…',
    );
    expect(notice, findsNothing);

    final answer = rooms.host.answers['roomMessages']!;
    rooms.host.answers['roomMessages'] = (_) => throw TimeoutException('slow');
    for (var tries = 0; tries < 3; tries++) {
      expect(notice, findsNothing);
      rooms.changes.add(null);
      await settle(tester);
    }
    expect(notice, findsOneWidget);
    expect(find.text('Hello there'), findsOneWidget);

    rooms.host.answers['roomMessages'] = answer;
    rooms.changes.add(null);
    await settle(tester);
    expect(notice, findsNothing);
    expect(find.text('Hello there'), findsOneWidget);
    await close(tester);
  });
}
