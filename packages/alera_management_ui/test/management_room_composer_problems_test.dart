import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_room_several_bots_test.dart' hide main;
import 'management_rooms_test.dart' hide main;

/// What was chosen is neither dropped nor sent to someone else unasked.

const _takesNoFiles =
    'This Host does not take files now. Remove them to send only the text.';
const _oneBot = 'This Host sends to one Bot at a time. Keep only one.';

final _attach = find.byKey(const Key('management-room-attach'));
final _removeFile = find.byTooltip('Remove Attachment');

Future<void> _offers(
  WidgetTester tester,
  Rooms rooms,
  List<String> features,
) async {
  rooms.extra = {...rooms.extra, 'features': features};
  rooms.changes.add(null);
  await settle(tester);
}

Future<void> _open(WidgetTester tester, Widget panel) async {
  await tester.pumpWidget(panel);
  await settle(tester);
}

Future<void> _write(WidgetTester tester, String text) async {
  await tester.enterText(input, text);
  await settle(tester);
}

void main() {
  testWidgets('files wait while the Host does not take them', (tester) async {
    final rooms = SeveralBots(features: const ['attachments']);
    await _open(
      tester,
      rooms.panel(
        pickFiles: () async => [ManagementAttachment.file(r'C:\work\plan.md')],
      ),
    );
    await tester.tap(_attach);
    await settle(tester);
    await _write(tester, 'Read it');
    await _offers(tester, rooms, const []);
    expect(find.text(_takesNoFiles), findsOneWidget);
    await send(tester);
    expect(rooms.posted, isEmpty);
    expect(written(tester), 'Read it');
    expect(find.text('plan.md'), findsOneWidget);
    await tester.tap(_removeFile);
    await settle(tester);
    expect(find.text(_takesNoFiles), findsNothing);
    await send(tester);
    expect(rooms.posted.single['text'], 'Read it');
    expect(rooms.posted.single.containsKey('attachments'), isFalse);
    await close(tester);
  });

  testWidgets('several Bots are not sent to a Host that takes one', (
    tester,
  ) async {
    final rooms = SeveralBots();
    await _open(tester, rooms.panel());
    await name(tester, '@Sco', 'Scout');
    await name(tester, '@Wri', 'Writer');
    await _write(tester, 'Hi');
    await _offers(tester, rooms, const ['undo']);
    expect(find.text(_oneBot), findsOneWidget);
    await send(tester);
    expect(rooms.posted, isEmpty);
    expect(written(tester), 'Hi');
    await tester.tap(
      find.descendant(of: chip(bot), matching: find.byType(IconButton)),
    );
    await settle(tester);
    expect(find.text(_oneBot), findsNothing);
    await send(tester);
    expect(rooms.posted.single['target'], {'kind': 'bot', 'id': writer});
    expect(rooms.posted.single.containsKey('alsoTo'), isFalse);
    await close(tester);
  });
}
