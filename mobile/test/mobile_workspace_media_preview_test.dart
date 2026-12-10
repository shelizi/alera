import 'dart:io';
import 'dart:typed_data';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_media_preview.dart';
import 'package:test/test.dart';

void main() {
  late Directory temp;
  setUp(
    () async => temp = await Directory.systemTemp.createTemp('media-test-'),
  );
  tearDown(() async => temp.delete(recursive: true));

  MobileWorkspaceDirectoryEntry entry(
    int size, {
    String path = 'assets/clip.mp4',
    bool folder = false,
  }) => MobileWorkspaceDirectoryEntry(
    name: path.split('/').last,
    relativePath: path,
    isDirectory: folder,
    sizeBytes: size,
  );

  Uint8List mp4(int size) => Uint8List(size)
    ..setRange(0, 12, [0, 0, 0, 20, 102, 116, 121, 112, 105, 115, 111, 109]);

  MobileWorkspaceFileRange page(
    List<int> data,
    String path,
    int offset,
    int length, {
    String mime = 'video/mp4',
    bool isText = false,
    int? total,
    int? actualOffset,
    int? next,
    int? shortLength,
  }) {
    final bytes = data.sublist(offset, offset + (shortLength ?? length));
    return MobileWorkspaceFileRange(
      relativePath: path,
      offset: actualOffset ?? offset,
      nextOffset: next ?? offset + bytes.length,
      totalBytes: total ?? data.length,
      mimeType: mime,
      isText: isText,
      bytes: bytes,
    );
  }

  test('supported formats require a matching container signature', () {
    expect(
      WorkspaceMediaFormat.forPath('music/SONG.MP3'),
      WorkspaceMediaFormat.mp3,
    );
    expect(WorkspaceMediaFormat.forPath('file.mp4.exe'), isNull);
    expect(WorkspaceMediaFormat.forPath('.mp4'), isNull);
    expect(WorkspaceMediaFormat.mp3.matchesHeader([73, 68, 51, 4]), isTrue);
    expect(WorkspaceMediaFormat.mp3.matchesHeader([255, 251, 144, 0]), isTrue);
    expect(
      WorkspaceMediaFormat.wav.matchesHeader([
        82,
        73,
        70,
        70,
        0,
        0,
        0,
        0,
        87,
        65,
        86,
        69,
      ]),
      isTrue,
    );
    expect(WorkspaceMediaFormat.ogg.matchesHeader([79, 103, 103, 83]), isTrue);
    expect(WorkspaceMediaFormat.flac.matchesHeader([102, 76, 97, 67]), isTrue);
    expect(WorkspaceMediaFormat.m4a.matchesHeader(mp4(12)), isTrue);
    expect(WorkspaceMediaFormat.webm.matchesHeader([26, 69, 223, 163]), isTrue);
    for (final format in WorkspaceMediaFormat.values) {
      expect(format.matchesHeader([1, 2, 3]), isFalse);
    }
  });

  test(
    'downloads exactly three bounded chunks, reports progress, and cleans up',
    () async {
      final bytes = mp4(maxMobileWorkspaceFileRangeBytes * 2 + 25);
      final offsets = <int>[];
      final progress = <int>[];
      final preview = await downloadWorkspaceMediaPreview(
        entry: entry(bytes.length),
        temporaryRoot: temp,
        isCurrent: () => true,
        read: (path, offset, length) async {
          offsets.add(offset);
          expect(length, lessThanOrEqualTo(maxMobileWorkspaceFileRangeBytes));
          return page(bytes, path, offset, length);
        },
        onProgress: (received, total) {
          expect(total, bytes.length);
          progress.add(received);
        },
      );
      expect(offsets, [
        0,
        maxMobileWorkspaceFileRangeBytes,
        maxMobileWorkspaceFileRangeBytes * 2,
      ]);
      expect(progress.last, bytes.length);
      expect(await preview.file.readAsBytes(), bytes);
      expect(preview.file.path, endsWith('preview.mp4'));
      expect(preview.file.path, isNot(contains('assets')));
      await preview.dispose();
      await preview.dispose();
      expect(await temp.list().toList(), isEmpty);
    },
  );

  test(
    'accepts old Host generic binary MIME for signature-verified media',
    () async {
      final bytes = mp4(20);
      final preview = await downloadWorkspaceMediaPreview(
        entry: entry(bytes.length),
        temporaryRoot: temp,
        isCurrent: () => true,
        read: (path, offset, length) async =>
            page(bytes, path, offset, length, mime: 'application/octet-stream'),
      );
      expect(preview.format, WorkspaceMediaFormat.mp4);
      await preview.dispose();
    },
  );

  test('refuses oversize, empty, directories, unsupported files before any request', () async {
    for (final e in [
      entry(maxWorkspaceMediaPreviewBytes + 1),
      entry(0),
      entry(10, folder: true),
      entry(10, path: 'document.pdf'),
    ]) {
      await expectLater(
        downloadWorkspaceMediaPreview(
          entry: e,
          temporaryRoot: temp,
          isCurrent: () => true,
          read: (_, _, _) async => throw TestFailure('Unexpected file request'),
        ),
        throwsStateError,
      );
    }
    expect(await temp.list().toList(), isEmpty);
  });

  for (final issue in [
    'path',
    'size',
    'offset',
    'next',
    'mime',
    'text',
    'short',
    'header',
    'byte',
  ]) {
    test('rejects invalid $issue response and deletes partial data', () async {
      final bytes = mp4(32).toList();
      if (issue == 'header') bytes[4] = 0;
      if (issue == 'byte') bytes[20] = 256;
      await expectLater(
        downloadWorkspaceMediaPreview(
          entry: entry(bytes.length),
          temporaryRoot: temp,
          isCurrent: () => true,
          read: (path, offset, length) async => page(
            bytes,
            issue == 'path' ? 'other.mp4' : path,
            offset,
            length,
            mime: issue == 'mime' ? 'image/png' : 'video/mp4',
            total: issue == 'size' ? 33 : null,
            actualOffset: issue == 'offset' ? 1 : null,
            next: issue == 'next' ? 33 : null,
            isText: issue == 'text',
            shortLength: issue == 'short' ? 12 : null,
          ),
        ),
        throwsFormatException,
      );
      expect(await temp.list().toList(), isEmpty);
    });
  }

  test('scope change after a range prevents further requests and removes partial file', () async {
    final bytes = mp4(maxMobileWorkspaceFileRangeBytes * 2);
    var current = true;
    var calls = 0;
    await expectLater(
      downloadWorkspaceMediaPreview(
        entry: entry(bytes.length),
        temporaryRoot: temp,
        isCurrent: () => current,
        read: (path, offset, length) async {
          calls++;
          if (calls == 2) current = false;
          return page(bytes, path, offset, length);
        },
      ),
      throwsStateError,
    );
    expect(calls, 2);
    expect(await temp.list().toList(), isEmpty);
  });

  test('changed MIME between chunks is rejected and cleaned', () async {
    final bytes = mp4(maxMobileWorkspaceFileRangeBytes + 12);
    await expectLater(
      downloadWorkspaceMediaPreview(
        entry: entry(bytes.length),
        temporaryRoot: temp,
        isCurrent: () => true,
        read: (path, offset, length) async => page(
          bytes,
          path,
          offset,
          length,
          mime: offset == 0 ? 'video/mp4' : 'application/octet-stream',
        ),
      ),
      throwsFormatException,
    );
    expect(await temp.list().toList(), isEmpty);
  });

  test('read failure removes partial file', () async {
    final bytes = mp4(maxMobileWorkspaceFileRangeBytes + 12);
    await expectLater(
      downloadWorkspaceMediaPreview(
        entry: entry(bytes.length),
        temporaryRoot: temp,
        isCurrent: () => true,
        read: (path, offset, length) async {
          if (offset > 0) throw StateError('Host disconnected');
          return page(bytes, path, offset, length);
        },
      ),
      throwsStateError,
    );
    expect(await temp.list().toList(), isEmpty);
  });
}
