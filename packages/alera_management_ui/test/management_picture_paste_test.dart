import 'dart:convert';
import 'dart:typed_data';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_chat_flow_test.dart' as single;
import 'management_room_files_test.dart' show enter, room;
import 'management_rooms_test.dart' as rooms;

final _png = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC',
);

/// What the clipboard of the phone holds.
class _Clipboard {
  _Clipboard({this.text, this.picture = true});
  final String? text;
  final bool picture;
  Object? failure;
  int looks = 0;
  int reads = 0;

  void install(WidgetTester tester) {
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async => switch (call.method) {
        'Clipboard.getData' => text == null ? null : {'text': text},
        'Clipboard.hasStrings' => {'value': text != null},
        _ => null,
      },
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        null,
      ),
    );
  }

  Future<bool> has() async {
    looks++;
    return picture;
  }

  Future<List<ManagementAttachment>> read() async {
    reads++;
    if (failure case final failure?) throw failure;
    return [managementPicture(_png, 'image/png')];
  }
}

Future<void> _pump(WidgetTester tester) async {
  for (var i = 0; i < 6; i++) {
    await tester.pump(const Duration(milliseconds: 100));
  }
}

/// Opens the group chat or a chat of one Bot, and returns its text field.
Future<Finder> _open(
  WidgetTester tester,
  _Clipboard clipboard, {
  required bool group,
  bool files = true,
}) async {
  clipboard.install(tester);
  if (group) {
    final host = room(files: files);
    Widget panel([double? width]) => host.panel(
      phone: true,
      width: width,
      pastedFiles: clipboard.read,
      hasPastedFiles: clipboard.has,
    );
    await tester.pumpWidget(panel());
    await enter(tester);
    await tester.pumpWidget(panel(360));
    await _pump(tester);
    return rooms.input;
  }
  await tester.pumpWidget(
    single.chat(
      single.Host(),
      phone: true,
      platform: ManagementChatPlatform(
        pastedFiles: files ? clipboard.read : null,
        hasPastedFiles: files ? clipboard.has : null,
      ),
    ),
  );
  await single.wait(tester);
  return single.input;
}

Future<void> _menu(WidgetTester tester, Finder field) async {
  await tester.longPress(field);
  await _pump(tester);
}

void main() {
  test('a picture is named after its content', () {
    for (final (bytes, type, name) in [
      (_png, 'image/jpeg', 'image.png'),
      (Uint8List.fromList([0xff, 0xd8, 0xff, 0]), '', 'image.jpg'),
      (Uint8List.fromList('GIF89a'.codeUnits), 'image/gif', 'image.gif'),
      (
        Uint8List.fromList('RIFF1234WEBP'.codeUnits),
        'image/webp',
        'image.webp',
      ),
      (Uint8List(4), 'image/heic', 'image.heic'),
    ]) {
      final picture = managementPicture(bytes, type);
      expect(picture.name, name);
      expect(picture.image, !name.endsWith('heic'));
      expect(picture.bytes, bytes);
    }
    for (final (bytes, type) in [
      (Uint8List(0), 'image/png'),
      (Uint8List(4), 'text/plain'),
      (Uint8List(4), 'image/../x'),
    ]) {
      expect(() => managementPicture(bytes, type), throwsFormatException);
    }
  });

  for (final group in [true, false]) {
    final chat = group ? 'the group chat' : 'a chat of a Bot';

    testWidgets('$chat pastes a picture from the menu', (tester) async {
      final clipboard = _Clipboard();
      final field = await _open(tester, clipboard, group: group);
      await _menu(tester, field);
      expect(find.text('Paste'), findsOneWidget);
      // Showing the menu looks, and only the choice reads.
      expect(clipboard.looks, greaterThan(0));
      expect(clipboard.reads, 0);
      await tester.tap(find.text('Paste'));
      await _pump(tester);
      expect(clipboard.reads, 1);
      expect(find.byTooltip('Remove Attachment'), findsOneWidget);
      expect(find.text('Paste'), findsNothing);

      // Reasons are the same as with the button, and the field stays the same.
      final state = tester.state(field);
      for (final (failure, words) in [
        (const ManagementAttachmentTooLarge(), 'larger than 10 MB'),
        (const FormatException('no'), 'could not be read'),
      ]) {
        clipboard.failure = failure;
        await _menu(tester, field);
        await tester.tap(find.text('Paste'));
        await _pump(tester);
        expect(find.textContaining(words), findsOneWidget);
        expect(tester.state(field), same(state));
      }
      expect(find.byTooltip('Remove Attachment'), findsOneWidget);
      await rooms.close(tester);
    });

    testWidgets('$chat pastes text as usual, also beside a picture', (
      tester,
    ) async {
      final clipboard = _Clipboard(text: 'words');
      final field = await _open(tester, clipboard, group: group);
      await _menu(tester, field);
      await tester.tap(find.text('Paste'));
      await _pump(tester);
      expect(tester.widget<TextField>(field).controller!.text, 'words');
      expect(clipboard.reads, 0);
      await rooms.close(tester);
    });

    testWidgets('$chat takes a picture of the keyboard', (tester) async {
      final field = await _open(tester, _Clipboard(), group: group);
      final insertion = tester
          .widget<TextField>(field)
          .contentInsertionConfiguration!;
      expect(insertion.allowedMimeTypes, contains('image/png'));
      insertion.onContentInserted(
        KeyboardInsertedContent(
          mimeType: 'image/png',
          uri: 'content://keyboard/1',
          data: _png,
        ),
      );
      await _pump(tester);
      expect(find.byTooltip('Remove Attachment'), findsOneWidget);
      insertion.onContentInserted(
        const KeyboardInsertedContent(
          mimeType: 'image/png',
          uri: 'content://keyboard/2',
        ),
      );
      await _pump(tester);
      expect(find.textContaining('could not be read'), findsOneWidget);
      insertion.onContentInserted(
        KeyboardInsertedContent(
          mimeType: 'image/png',
          uri: 'content://keyboard/3',
          data: Uint8List(ManagementAgentClient.maxUpload + 1)..setAll(0, _png),
        ),
      );
      await _pump(tester);
      expect(find.textContaining('larger than 10 MB'), findsOneWidget);
      expect(find.byTooltip('Remove Attachment'), findsOneWidget);
      await rooms.close(tester);
    });

    testWidgets('$chat offers nothing where files are not taken', (
      tester,
    ) async {
      final clipboard = _Clipboard();
      final field = await _open(tester, clipboard, group: group, files: false);
      expect(
        tester.widget<TextField>(field).contentInsertionConfiguration,
        isNull,
      );
      await _menu(tester, field);
      expect(find.text('Paste'), findsNothing);
      expect(clipboard.looks, 0);
      await rooms.close(tester);
    });
  }
}
