import 'dart:io';

import 'package:alera_management/alera_management.dart';
import 'package:alera_mobile/src/features/management_agent/infra/mobile_clipboard_pictures.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  final messenger =
      TestWidgetsFlutterBinding.ensureInitialized().defaultBinaryMessenger;
  late Directory cache;
  late List<MethodCall> calls;
  late bool text;
  late bool picture;
  late Future<Object?> Function() read;

  Future<Map<String, Object?>> leave(List<int> bytes, String type) async {
    final file = File('${cache.path}/picture-${calls.length}');
    await file.writeAsBytes(bytes);
    return {'path': file.path, 'mimeType': type};
  }

  setUp(() async {
    cache = await Directory.systemTemp.createTemp('pasted-');
    calls = [];
    text = false;
    picture = true;
    messenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async =>
          call.method == 'Clipboard.hasStrings' ? {'value': text} : null,
    );
    messenger.setMockMethodCallHandler(mobileClipboardPictureChannel, (
      call,
    ) async {
      calls.add(call);
      return call.method == 'has' ? picture : await read();
    });
  });
  tearDown(() async {
    messenger.setMockMethodCallHandler(SystemChannels.platform, null);
    messenger.setMockMethodCallHandler(mobileClipboardPictureChannel, null);
    await cache.delete(recursive: true);
  });

  test('a copied picture is attached and leaves no file behind', () async {
    read = () => leave([0xff, 0xd8, 0xff, 1], 'image/jpeg');
    final [file] = await pasteMobileClipboardPicture();
    expect(file.name, 'image.jpg');
    expect(file.image, isTrue);
    expect(file.bytes, [0xff, 0xd8, 0xff, 1]);
    expect(cache.listSync(), isEmpty);
    expect(calls.last.arguments, {'maxBytes': ManagementAgentClient.maxUpload});
  });

  test('looking and text never read the picture', () async {
    expect(await hasMobileClipboardPicture(), isTrue);
    text = true;
    expect(await pasteMobileClipboardPicture(), isEmpty);
    text = false;
    picture = false;
    expect(await pasteMobileClipboardPicture(), isEmpty);
    expect(calls.map((call) => call.method), isNot(contains('read')));
  });

  test('a refused picture says why, and its file is removed', () async {
    read = () => throw PlatformException(code: 'too_large');
    await expectLater(
      pasteMobileClipboardPicture(),
      throwsA(isA<ManagementAttachmentTooLarge>()),
    );
    read = () => throw PlatformException(code: 'unreadable');
    await expectLater(
      pasteMobileClipboardPicture(),
      throwsA(isA<PlatformException>()),
    );
    read = () => leave([1, 2, 3], 'text/plain');
    await expectLater(pasteMobileClipboardPicture(), throwsFormatException);
    read = () =>
        leave(List.filled(ManagementAgentClient.maxUpload + 1, 0), 'image/png');
    await expectLater(
      pasteMobileClipboardPicture(),
      throwsA(isA<ManagementAttachmentTooLarge>()),
    );
    expect(cache.listSync(), isEmpty);
  });

  test('a phone without the channel has no picture', () async {
    messenger.setMockMethodCallHandler(mobileClipboardPictureChannel, null);
    expect(await hasMobileClipboardPicture(), isFalse);
    expect(await pasteMobileClipboardPicture(), isEmpty);
  });
}
