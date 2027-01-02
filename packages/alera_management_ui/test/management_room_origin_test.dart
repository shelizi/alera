import 'package:alera_management_ui/src/management_message_rows.dart';
import 'package:alera_management_ui/src/management_room_origin.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('shows the words and opens what was sent on press', (
    tester,
  ) async {
    var open = false;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: StatefulBuilder(
            builder: (context, setState) => ManagementUserBubble(
              text: 'Fix the build',
              touch: true,
              room: ManagementRoomOrigin(
                lead: null,
                sent: '[Alera] wrapper\nFix the build',
                open: open,
                onOpen: (value) => setState(() => open = value),
              ),
            ),
          ),
        ),
      ),
    );
    expect(find.textContaining('[Alera]'), findsNothing);
    final tag = find.byKey(const ValueKey('management-room-origin'));
    expect(tester.getSize(tag).height, greaterThanOrEqualTo(40));
    await tester.tap(tag);
    await tester.pump();
    expect(find.textContaining('[Alera]'), findsOneWidget);
  });
}
