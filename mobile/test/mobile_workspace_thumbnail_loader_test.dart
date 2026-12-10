import 'dart:async';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_image_preview.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_thumbnail_loader.dart';
import 'package:flutter_test/flutter_test.dart';

Future<Uint8List> _png(int width, int height) async {
  final recorder = ui.PictureRecorder();
  ui.Canvas(recorder).drawColor(const ui.Color(0xff336699), ui.BlendMode.src);
  final picture = recorder.endRecording();
  final image = await picture.toImage(width, height);
  try {
    final data = (await image.toByteData(format: ui.ImageByteFormat.png))!;
    return data.buffer.asUint8List(data.offsetInBytes, data.lengthInBytes);
  } finally {
    image.dispose();
    picture.dispose();
  }
}

MobileWorkspaceDirectoryEntry _entry(String path, int size) => MobileWorkspaceDirectoryEntry(
  name: path.split('/').last, relativePath: path, isDirectory: false, sizeBytes: size,
);

MobileWorkspaceFileRange _range(String path, int offset, int length, Uint8List bytes, {
  String mime = 'image/png', int? total, String? returnedPath,
}) {
  final end = (offset + length).clamp(0, bytes.length);
  return MobileWorkspaceFileRange(
    relativePath: returnedPath ?? path, offset: offset, nextOffset: end,
    totalBytes: total ?? bytes.length, mimeType: mime, isText: false,
    bytes: bytes.sublist(offset, end),
  );
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('thumbnail decodes a real image, preserves dimensions and bounds the rendered frame', () async {
    final bytes = await _png(640, 320);
    final requests = <(String, int, int)>[];
    final thumbnail = await loadWorkspaceThumbnail(
      _entry('a.png', bytes.length), (path, offset, length) async {
        requests.add((path, offset, length));
        return _range(path, offset, length, bytes);
      }, isCurrent: () => true,
    );
    expect(requests, [('a.png', 0, bytes.length)]);
    expect(thumbnail.width, 640);
    expect(thumbnail.height, 320);
    expect(thumbnail.mimeType, 'image/png');
    final buffer = await ui.ImmutableBuffer.fromUint8List(thumbnail.bytes);
    final descriptor = await ui.ImageDescriptor.encoded(buffer);
    try {
      expect(descriptor.width, 192);
      expect(descriptor.height, 96);
    } finally {
      descriptor.dispose();
      buffer.dispose();
    }
  });

  test('thumbnail rejects changed paths, sizes, unsupported MIME and corrupt bytes', () async {
    final bytes = await _png(2, 2);
    final entry = _entry('a.png', bytes.length);
    for (final read in <WorkspaceThumbnailRead>[
      (path, offset, length) async => _range(path, offset, length, bytes, returnedPath: 'other.png'),
      (path, offset, length) async => _range(path, offset, length, bytes, total: bytes.length + 1),
      (path, offset, length) async => _range(path, offset, length, bytes, mime: 'image/svg+xml'),
      (path, offset, length) async => _range(path, offset, length, Uint8List(bytes.length)),
    ]) {
      await expectLater(loadWorkspaceThumbnail(entry, read, isCurrent: () => true), throwsFormatException);
    }
    final corrupt = Uint8List.fromList([137, 80, 78, 71, 13, 10, 26, 10]);
    await expectLater(loadWorkspaceThumbnail(
      _entry('bad.png', corrupt.length),
      (path, offset, length) async => _range(path, offset, length, corrupt),
      isCurrent: () => true,
    ), throwsA(anything));
  });

  test('thumbnail rejects excessive image dimensions before creating the codec', () async {
    final bytes = await _png(8193, 1);
    final preview = MobileWorkspaceImagePreview(relativePath: 'wide.png', mimeType: 'image/png', bytes: bytes);
    await expectLater(decodeWorkspaceThumbnail(preview), throwsFormatException);
  });

  test('automatic loader limits transfer, concurrency and retries, and reuses identical requests', () async {
    final bytes = await _png(2, 2);
    final pending = <String, Completer<MobileWorkspaceFileRange>>{};
    final loader = MobileWorkspaceThumbnailLoader(
      isCurrent: () => true,
      maxRequests: 3, maxTransferBytes: bytes.length * 3,
      read: (path, offset, length) => (pending[path] = Completer<MobileWorkspaceFileRange>()).future,
    );
    addTearDown(loader.dispose);
    final a = _entry('a.png', bytes.length);
    final b = _entry('b.png', bytes.length);
    final c = _entry('c.png', bytes.length);
    expect(loader.request(_entry('large.png', maxAutomaticThumbnailBytes + 1)), isNull);
    expect(loader.request(_entry('document.pdf', 5)), isNull);
    final first = loader.request(a)!;
    expect(loader.request(a), same(first));
    final second = loader.request(b)!;
    final third = loader.request(c)!;
    expect(loader.request(_entry('d.png', bytes.length)), isNull);
    await Future<void>.delayed(Duration.zero);
    expect(pending.keys, ['a.png', 'b.png']);
    pending['a.png']!.complete(_range('a.png', 0, bytes.length, bytes));
    expect(await first, isNotNull);
    expect(pending.keys, ['a.png', 'b.png', 'c.png']);
    pending['b.png']!.completeError(StateError('offline'));
    expect(await second, isNull);
    expect(loader.request(b), same(second));
    pending['c.png']!.complete(_range('c.png', 0, bytes.length, bytes));
    expect(await third, isNotNull);
    expect(loader.cached(a), same(first));
  });

  test('automatic loader does not read beyond transfer budget or after disposal', () async {
    final bytes = await _png(2, 2);
    final pending = <String, Completer<MobileWorkspaceFileRange>>{};
    var current = true;
    final loader = MobileWorkspaceThumbnailLoader(
      isCurrent: () => current,
      maxRequests: 32, maxTransferBytes: bytes.length * 3,
      read: (path, offset, length) => (pending[path] = Completer<MobileWorkspaceFileRange>()).future,
    );
    final a = loader.request(_entry('a.png', bytes.length))!;
    final b = loader.request(_entry('b.png', bytes.length))!;
    final c = loader.request(_entry('c.png', bytes.length))!;
    expect(loader.request(_entry('d.png', bytes.length)), isNull);
    await Future<void>.delayed(Duration.zero);
    expect(pending.keys, ['a.png', 'b.png']);
    current = false;
    loader.dispose();
    expect(await c, isNull);
    pending['a.png']!.complete(_range('a.png', 0, bytes.length, bytes));
    pending['b.png']!.complete(_range('b.png', 0, bytes.length, bytes));
    expect(await a, isNull);
    expect(await b, isNull);
    expect(pending.keys, ['a.png', 'b.png']);
    expect(loader.request(_entry('e.png', 1)), isNull);
  });
}
