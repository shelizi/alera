import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

void main() {
  testWidgets('what waits for one Host never leaves through another', (
    tester,
  ) async {
    final first = Rooms()..host.memory.selectedRoom = '';
    final second = Rooms()..host.memory.selectedRoom = '';
    await tester.pumpWidget(first.panel(connected: false));
    await settle(tester);
    await tester.enterText(input, 'for the first Host');
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-room-send')));
    await settle(tester);

    // The same panel now shows the other Host, as connected.
    await tester.pumpWidget(second.panel());
    await settle(tester);
    expect(second.posted, isEmpty);
    expect(second.host.memory.roomOutgoing, isEmpty);
    expect(first.posted, isEmpty);
    expect(find.text('for the first Host'), findsNothing);
    expect(first.host.memory.roomOutgoing.single.text, 'for the first Host');

    await tester.pumpWidget(first.panel());
    await settle(tester);
    expect(first.posted.single['text'], 'for the first Host');
    expect(second.posted, isEmpty);
    await close(tester);
  });
}
