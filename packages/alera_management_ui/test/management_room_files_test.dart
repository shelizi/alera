import 'dart:convert';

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

  testWidgets('files named in the words are shown below them on a phone', (
    tester,
  ) async {
    final rooms = room();
    // One transparent pixel.
    const pixel =
        'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==';
    final asked = <ManagementJson>[];
    rooms.host.answers['attachmentContent'] = (request) {
      asked.add(request);
      final data = request['ref'] == 'shot'
          ? pixel
          : base64Encode(utf8.encode('all is well'));
      return {'size': base64Decode(data).length, 'data': data, 'next': null};
    };
    rooms.say(
      r'See C:\work\shot.png, C:\work\log.txt and C:\gone.png',
      more: {
        'author': 'bot',
        'authorId': bot,
        'authorName': 'Lead',
        'namedFiles': [
          {'name': 'shot.png', 'image': true, 'ref': 'shot'},
          {'name': 'log.txt', 'image': false, 'ref': 'log'},
        ],
      },
    );
    rooms.host.memory.selectedRoom = '';
    await tester.pumpWidget(rooms.panel(expanded: false, phone: true));
    await settle(tester);
    // The words stay, and a file that is gone is only words.
    expect(find.textContaining('gone.png', findRichText: true), findsOneWidget);
    expect(find.text('gone.png'), findsNothing);
    expect(find.bySemanticsLabel('shot.png'), findsOneWidget);
    expect(asked.single, containsPair('messageId', 'message-1'));
    await tester.tap(find.text('log.txt'));
    await settle(tester);
    expect(find.textContaining('all is well'), findsOneWidget);
    await close(tester);
  });

  testWidgets('names of files in a report open them, on a phone too', (
    tester,
  ) async {
    final code = [
      for (var i = 1; i <= 200; i++)
        i == 120 ? 'void main() => runApp(const App());' : '// line $i',
    ].join('\n');
    Map<String, Object?> file(String shown, String project, String worktree) =>
        {
          'name': shown.split('/').last,
          'image': false,
          'path': '/work/$worktree/$shown',
          'ref': 'ref-$shown',
          'shown': shown,
          'project': project,
          'worktree': worktree,
        };
    for (final phone in [false, true]) {
      final rooms = room();
      rooms.host.answers['attachmentContent'] = (request) {
        expect(request['ref'], 'ref-lib/main.dart');
        final data = base64Encode(utf8.encode(code));
        return {'size': code.length, 'data': data, 'next': null};
      };
      rooms.say(
        '修好了 `main.dart:120`，測試在 main_test.dart，樣式照 site.css。沒有 gone.dart。',
        more: {
          'author': 'bot',
          'authorId': bot,
          'authorName': 'Lead',
          'fileLinks': [
            {
              'text': 'main.dart:120',
              'line': 120,
              'near': true,
              'more': false,
              'files': [file('lib/main.dart', 'Alera', 'fix-login')],
            },
            {
              'text': 'main_test.dart',
              'line': null,
              'near': true,
              'more': false,
              'files': [
                file('test/main_test.dart', 'Alera', 'fix-login'),
                file('mobile/test/main_test.dart', 'Alera', 'fix-login'),
              ],
            },
            {
              'text': 'site.css',
              'line': null,
              'near': false,
              'more': false,
              'files': [file('web/site.css', 'Homepage', 'main')],
            },
          ],
        },
      );
      rooms.host.memory.selectedRoom = '';
      await tester.pumpWidget(rooms.panel(expanded: !phone, phone: phone));
      await settle(tester);
      // shot: link-card
      await tester.tapOnText(find.textRange.ofSubstring('main_test.dart'));
      await tester.pump(const Duration(milliseconds: 500));
      await tester.pump(const Duration(milliseconds: 500));
      expect(find.text('mobile/test/main_test.dart'), findsOneWidget);
      expect(find.text('Alera › fix-login'), findsNWidgets(2));
      // shot: link-list
      await tester.tapAt(const Offset(3, 3));
      await tester.pump(const Duration(milliseconds: 500));
      await tester.pump(const Duration(milliseconds: 500));
      if (phone) {
        await tester.tapOnText(find.textRange.ofSubstring('main.dart:120'));
        await settle(tester);
        await tester.pump(const Duration(milliseconds: 500));
        expect(find.textContaining('runApp'), findsOneWidget);
        expect(find.text('Alera › fix-login'), findsOneWidget);
        // shot: link-phone
      }
      await close(tester);
    }
  });

  test('a file that was sent and is named is shown once', () {
    final message = ManagementRoomMessage.fromJson({
      'sequence': 1,
      'id': 'one',
      'projectId': '',
      'author': 'bot',
      'authorName': 'Lead',
      'text': '/work/a.png and /work/b.png',
      'attachments': [
        {'name': 'a.png', 'path': '/work/a.png', 'image': true},
      ],
      'namedFiles': [
        {'name': 'a.png', 'path': '/work/a.png', 'image': true},
        {'name': 'b.png', 'path': '/work/b.png', 'image': true},
      ],
    })!;
    expect(message.files.map((file) => file.name), ['a.png', 'b.png']);
  });
}
