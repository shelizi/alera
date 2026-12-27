import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_management_ui/src/management_attachments.dart';
import 'package:alera_management_ui/src/management_file_access.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

final _pixel = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==',
);

void main() {
  late Directory folder;
  final opened = <String>[];
  setUp(() {
    folder = Directory.systemTemp.createTempSync('alera-preview-');
    opened.clear();
  });
  tearDown(() {
    try {
      folder.deleteSync(recursive: true);
    } on FileSystemException {
      // Windows still holds a picture that was just shown.
    }
  });

  String file(String name, List<int> content) =>
      (File('${folder.path}/$name')..writeAsBytesSync(content)).path;

  ManagementFileAccess access({
    bool local = true,
    bool tabs = false,
    Future<Uint8List?> Function(ManagementAttachment, int)? fetch,
    List<ManagementOpenFile>? shown,
  }) {
    final platform = ManagementChatPlatform(
      openFile: (path) async {
        opened.addAll(['open', path]);
        return true;
      },
      revealFile: (path) async {
        opened.addAll(['reveal', path]);
        return true;
      },
      openWorkspaceFile: tabs
          ? (path) async {
              if (!path.endsWith('mine.txt')) return false;
              opened.addAll(['workspace', path]);
              return true;
            }
          : null,
      showFile: tabs ? shown!.add : null,
    );
    return ManagementFileAccess(
      platform: () => platform,
      local: local,
      fetch: fetch ?? (_, _) async => throw StateError('no Host'),
    );
  }

  Future<void> show(
    WidgetTester tester,
    ManagementFileAccess access,
    List<ManagementAttachment> items,
  ) => tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: ManagementFileScope(
          access: access,
          child: ManagementAttachmentChips(
            items: items,
            localFiles: access.local,
          ),
        ),
      ),
    ),
  );

  Future<void> settle(WidgetTester tester) async {
    // Every step of reading a file completes outside of the test's clock.
    for (var i = 0; i < 12; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 20)),
      );
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  Future<void> press(WidgetTester tester, Finder target) async {
    await tester.tap(target);
    await settle(tester);
  }

  testWidgets('a picture opens over the window and can be enlarged', (
    tester,
  ) async {
    await show(tester, access(), [
      ManagementAttachment.file(file('shot.png', _pixel)),
    ]);
    await settle(tester);
    expect(tester.getSize(find.byType(Image)).height, 180);
    await press(tester, find.byType(Image));
    final viewer = tester.widget<InteractiveViewer>(
      find.byType(InteractiveViewer),
    );
    double scale() =>
        viewer.transformationController!.value.getMaxScaleOnAxis();
    await tester.tap(find.byTooltip('Zoom In'));
    expect(scale(), greaterThan(1.3));
    await tester.tap(find.byTooltip('Fit to Window'));
    expect(scale(), 1);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.byType(Dialog), findsNothing);
    expect(opened, isEmpty);
  });

  testWidgets('text is told by its content, whatever its name', (tester) async {
    await show(tester, access(), [
      ManagementAttachment.file(file('LICENSE', utf8.encode('Do what 你 want'))),
    ]);
    await press(tester, find.text('LICENSE'));
    expect(find.text('Do what 你 want'), findsOneWidget);
    await tester.tap(find.byTooltip('Open With Default App'));
    expect(opened.first, 'open');
    await tester.tap(find.byTooltip('Close'));
    await tester.pumpAndSettle();
    expect(find.byType(Dialog), findsNothing);
  });

  testWidgets('a program is shown in its folder and never started', (
    tester,
  ) async {
    await show(tester, access(), [
      ManagementAttachment.file(file('setup.exe', [77, 90, 0, 3])),
      ManagementAttachment.file(file('run.bat', utf8.encode('@echo off'))),
      ManagementAttachment.file(file('data.zip', [80, 75, 0, 4])),
    ]);
    await press(tester, find.text('setup.exe'));
    expect(opened.first, 'reveal');
    opened.clear();
    await press(tester, find.text('data.zip'));
    expect(opened.first, 'open');
    opened.clear();
    // What a script does can be read.
    await press(tester, find.text('run.bat'));
    expect(find.text('@echo off'), findsOneWidget);
    expect(find.byTooltip('Open With Default App'), findsNothing);
    expect(find.byTooltip('Show in Folder'), findsOneWidget);
    expect(opened, isEmpty);
  });

  testWidgets('a missing file says so', (tester) async {
    await show(tester, access(), [
      ManagementAttachment.file('${folder.path}/gone.txt'),
    ]);
    await press(tester, find.text('gone.txt'));
    expect(find.text('The file is no longer there.'), findsOneWidget);
  });

  testWidgets('an app with tabs shows it in one', (tester) async {
    final shown = <ManagementOpenFile>[];
    await show(tester, access(tabs: true, shown: shown), [
      ManagementAttachment.file(file('mine.txt', utf8.encode('mine'))),
      ManagementAttachment.file(file('else.txt', utf8.encode('other'))),
    ]);
    await press(tester, find.text('mine.txt'));
    expect(opened.first, 'workspace');
    expect(shown, isEmpty);
    await press(tester, find.text('else.txt'));
    expect(shown.single.name, 'else.txt');
    expect(find.byType(Dialog), findsNothing);
    // It stands on its own once the chat is gone.
    await tester.pumpWidget(
      MaterialApp(home: Scaffold(body: shown.single.view)),
    );
    expect(find.text('other'), findsOneWidget);
    expect(find.byTooltip('Close'), findsNothing);
  });

  testWidgets('a phone loads what the Host has', (tester) async {
    final asked = <(String?, int)>[];
    final files = access(
      local: false,
      fetch: (item, limit) async {
        asked.add((item.ref, limit));
        return item.image ? _pixel : utf8.encode('from the Host');
      },
    );
    final items = ManagementAttachment.listFrom([
      {'name': 'shot.png', 'image': true, 'ref': 'a'},
      {'name': 'notes.txt', 'image': false, 'ref': 'b'},
      {'name': 'old.txt', 'image': false},
    ], messageId: 'm1');
    await show(tester, files, items);
    await tester.pumpAndSettle();
    expect(find.byType(Image), findsOneWidget);
    expect(asked, [('a', ManagementFileAccess.unasked)]);
    await show(tester, files, items);
    expect(asked, hasLength(1));
    await press(tester, find.text('notes.txt'));
    expect(find.text('from the Host'), findsOneWidget);
    await tester.tap(find.byTooltip('Close'));
    await tester.pumpAndSettle();
    // An older Host offers no content.
    await press(tester, find.text('old.txt'));
    expect(find.byType(Dialog), findsNothing);
  });

  test('content is read in parts and not beyond the limit', () async {
    final whole = Uint8List.fromList(List.generate(10, (i) => i));
    final asked = <Map<String, Object?>>[];
    final client = ManagementAgentClient((method, payload, timeout) async {
      asked.add(payload);
      final offset = payload['offset']! as int;
      final end = offset + 4 > 10 ? 10 : offset + 4;
      return {
        'size': 10,
        'data': base64Encode(whole.sublist(offset, end)),
        'next': end == 10 ? null : end,
      };
    });
    final item = ManagementAttachment.listFrom([
      {'name': 'a', 'ref': 'r'},
    ]).single;
    expect(
      await client.attachmentContent(item, sessionId: 's', limit: 10),
      whole,
    );
    expect(asked.map((request) => request['offset']), [0, 4, 8]);
    expect(asked.first['managementSessionId'], 's');
    expect(
      await client.attachmentContent(item, sessionId: 's', limit: 9),
      isNull,
    );
  });

  test('a cut text loses only its last character', () {
    final bytes = Uint8List.fromList(utf8.encode('ab你'));
    expect(managementFileText(Uint8List.sublistView(bytes, 0, 4)), 'ab');
    expect(managementFileText(Uint8List.fromList([97, 0])), isNull);
    expect(managementFileText(Uint8List.fromList([255, 254, 97, 0])), 'a');
    expect(
      managementFileText(Uint8List.fromList([97, 233, 97, 97, 97, 97])),
      isNull,
    );
  });
}
