import 'dart:typed_data';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_composer_editor.dart';
import 'package:alera_management_ui/src/management_room_messages.dart';
import 'package:alera_management_ui/src/management_room_view.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

void main() {
  testWidgets('writing, files and recipients leave the messages as they are', (
    tester,
  ) async {
    final rooms = Rooms()
      ..say('Hello there', id: 'one')
      ..unread = 0
      ..extra = {
        'features': ['attachments'],
      }
      ..host.memory.selectedRoom = '';
    await tester.pumpWidget(rooms.panel(expanded: false, phone: true));
    await settle(tester);

    var drawn = 0;
    debugOnRebuildDirtyWidget = (element, _) {
      if (element.widget is ManagementRoomMessages) drawn++;
    };
    addTearDown(() => debugOnRebuildDirtyWidget = null);

    await tester.enterText(input, 'Hello');
    await settle(tester);

    (tester.state(
      find.byType(ManagementRoomView),
    ) as ManagementRoomComposerEditor).attach([
      ManagementAttachment(name: 'a.txt', bytes: Uint8List.fromList([1])),
    ]);
    await settle(tester);
    expect(find.textContaining('a.txt'), findsOneWidget);

    await tester.enterText(input, '@sco');
    await settle(tester);
    await tester.tap(find.text('Scout').last);
    await settle(tester);
    expect(drawn, 0);

    // The count does see them being drawn.
    rooms.say('from another app');
    rooms.changes.add('app');
    await settle(tester);
    expect(drawn, greaterThan(0));

    debugOnRebuildDirtyWidget = null;
    await close(tester);
  });
}
