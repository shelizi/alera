import 'dart:typed_data';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_chat_flow_test.dart' show id;
import 'management_rooms_test.dart' hide main;

final attach = find.byKey(const Key('management-room-attach'));
final send = find.byKey(const Key('management-room-send'));

Rooms room({bool files = true}) => Rooms()
  ..unread = 0
  ..lead = bot
  ..leadSettings = {
    'id': bot,
    'name': 'Lead',
    'provider': 'claude',
    'chatId': id,
  }
  ..extra = {
    if (files) 'features': ['attachments'],
  };

Future<void> enter(WidgetTester tester) async {
  await settle(tester);
  await tester.tap(find.byKey(entrance));
  await settle(tester);
}

void main() {
  testWidgets('chosen files wait in the draft and go with the message', (
    tester,
  ) async {
    final rooms = room();
    final panel = rooms.panel(
      pickFiles: () async => [
        ManagementAttachment.file(r'C:\work\notes.txt'),
        ManagementAttachment.file(r'C:\work\plan.md'),
      ],
    );
    await tester.pumpWidget(panel);
    await enter(tester);
    await tester.tap(attach);
    await settle(tester);
    await tester.tap(find.byTooltip('Remove Attachment').last);
    await tester.pump();
    expect(find.text('notes.txt'), findsOneWidget);
    expect(find.text('plan.md'), findsNothing);

    // Like the text, they are still there after the chat was closed.
    await close(tester);
    await tester.pumpWidget(panel);
    await settle(tester);
    expect(find.text('notes.txt'), findsOneWidget);
    await tester.tap(send);
    await settle(tester);
    expect(rooms.posted.single['attachments'], [
      {'path': r'C:\work\notes.txt'},
    ]);
    expect(find.byTooltip('Remove Attachment'), findsNothing);
    expect(rooms.host.memory.roomAttachments, isEmpty);
    await close(tester);
  });

  testWidgets('a message shows its files', (tester) async {
    final rooms = room()
      ..say(
        'Read this',
        more: {
          'author': 'user',
          'authorName': 'You',
          'attachments': [
            {'name': 'report.pdf', 'image': false},
          ],
        },
      );
    await tester.pumpWidget(rooms.panel(phone: true, expanded: false));
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-session-selector')));
    await tester.pumpAndSettle();
    await enter(tester);
    expect(find.text('report.pdf'), findsOneWidget);
    await close(tester);
  });

  testWidgets('content of a phone is uploaded once, also after a failure', (
    tester,
  ) async {
    final rooms = room()..refuse = true;
    await tester.pumpWidget(
      rooms.panel(
        pickFiles: () async => [
          ManagementAttachment.upload('a.txt', Uint8List(3)),
        ],
      ),
    );
    await enter(tester);
    await tester.tap(attach);
    await settle(tester);
    await tester.enterText(input, 'Look');
    await tester.tap(send);
    await settle(tester);
    rooms.refuse = false;
    await tester.tap(find.text('Retry'));
    await settle(tester);
    final uploads = rooms.host.requests.where(
      (request) => request.$1 == 'uploadAttachment',
    );
    expect(uploads.single.$2['managementSessionId'], id);
    expect(rooms.posted, hasLength(2));
    expect(rooms.posted.last['attachments'], [
      {'id': uploads.single.$2['uploadId']},
    ]);
    await close(tester);
  });

  testWidgets('pasting takes files, and text without the feature', (
    tester,
  ) async {
    for (final files in [true, false]) {
      final rooms = room(files: files);
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        (call) async => switch (call.method) {
          'Clipboard.getData' => {'text': 'words'},
          'Clipboard.hasStrings' => {'value': true},
          _ => null,
        },
      );
      await tester.pumpWidget(
        rooms.panel(
          pickFiles: () async => const [],
          pastedFiles: () async => [ManagementAttachment.file('/tmp/a.png')],
        ),
      );
      await enter(tester);
      expect(attach, files ? findsOneWidget : findsNothing);
      await tester.tap(input);
      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyV);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      await settle(tester);
      final kept = rooms.host.memory.roomAttachments;
      expect(kept.map((file) => file.name), files ? ['a.png'] : isEmpty);
      expect(
        tester.widget<TextField>(input).controller!.text,
        files ? '' : 'words',
      );
      await close(tester);
    }
  });
}
