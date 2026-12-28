import 'package:alera_management_ui/src/management_localizations.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

const _noAnswer = 'This turn ended without an answer.';

void main() {
  testWidgets('a turn without an answer is told in the language of the app', (
    tester,
  ) async {
    const lead = {'author': 'bot', 'authorName': 'Scout'};
    final rooms = Rooms()
      ..say(_noAnswer, more: lead)
      ..say('$_noAnswer Really.', more: lead);
    await tester.pumpWidget(
      ManagementLocaleScope(
        locale: const Locale('zh', 'TW'),
        child: rooms.panel(),
      ),
    );
    await settle(tester);
    await tester.tap(find.byKey(entrance));
    await settle(tester);
    expect(find.textContaining('這一輪結束了，但沒有回答。'), findsOneWidget);
    // Only the exact words of the Host are its own.
    expect(find.textContaining(_noAnswer), findsOneWidget);
    await close(tester);
  });
}
