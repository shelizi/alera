import 'dart:io';
import 'dart:typed_data';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_file_export.dart';
import 'package:path/path.dart' as p;
import 'package:test/test.dart';

const chunk = maxMobileWorkspaceFileRangeBytes;

MobileWorkspaceDirectoryEntry entry(
  String name,
  int size, {
  String? path,
  bool directory = false,
}) => MobileWorkspaceDirectoryEntry(
  name: name,
  relativePath: path ?? 'assets/$name',
  isDirectory: directory,
  sizeBytes: size,
);

Uint8List data(int offset, int count) =>
    Uint8List.fromList(List.generate(count, (index) => (index + offset) % 251));

MobileWorkspaceFileRange receipt(
  String path,
  int offset,
  int count,
  int total, {
  String? responsePath,
  int? responseOffset,
  int? responseNext,
  int? responseTotal,
  List<int>? bytes,
  String mime = 'application/octet-stream',
  bool isText = false,
}) => MobileWorkspaceFileRange(
  relativePath: responsePath ?? path,
  offset: responseOffset ?? offset,
  nextOffset: responseNext ?? offset + count,
  totalBytes: responseTotal ?? total,
  mimeType: mime,
  isText: isText,
  bytes: bytes ?? data(offset, count),
);

void main() {
  late Directory temp;
  Directory cache() => Directory(p.join(temp.path, workspaceExportCacheName));
  Future<List<FileSystemEntity>> exports() async =>
      await cache().exists() ? cache().list().toList() : [];

  setUp(
    () async =>
        temp = await Directory.systemTemp.createTemp('alera-export-test-'),
  );
  tearDown(() async => temp.delete(recursive: true));

  Future<WorkspaceFileExport> download(
    MobileWorkspaceDirectoryEntry item, {
    WorkspaceExportRead? read,
    bool Function()? current,
    void Function(int, int)? progress,
  }) => downloadWorkspaceFileExport(
    entry: item,
    temporaryRoot: temp,
    isCurrent: current ?? () => true,
    read:
        read ??
        (path, offset, length) async => receipt(
          path,
          offset,
          item.sizeBytes == 0 ? 0 : length,
          item.sizeBytes,
        ),
    onProgress: progress,
  );

  test(
    'streams exact chunks into an original-named complete local file',
    () async {
      final size = chunk * 2 + 17;
      final item = entry('report.xlsx', size);
      final requests = <(String, int, int)>[];
      final progress = <(int, int)>[];
      final file = await download(
        item,
        read: (path, offset, count) async {
          requests.add((path, offset, count));
          return receipt(path, offset, count, size);
        },
        progress: (received, total) => progress.add((received, total)),
      );
      try {
        expect(requests, [
          (item.relativePath, 0, chunk),
          (item.relativePath, chunk, chunk),
          (item.relativePath, chunk * 2, 17),
        ]);
        expect(progress, [(chunk, size), (chunk * 2, size), (size, size)]);
        expect(p.basename(file.file.path), 'report.xlsx');
        expect(
          file.mimeType,
          'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
        );
        expect(file.sizeBytes, size);
        expect(await file.file.readAsBytes(), data(0, size));
        expect(
          await file.file.parent.list().map((e) => p.basename(e.path)).toList(),
          ['report.xlsx'],
        );
      } finally {
        await file.dispose();
      }
      expect(await exports(), isEmpty);
    },
  );

  test(
    'empty files require one exact Host receipt and produce zero bytes',
    () async {
      final item = entry('empty.txt', 0);
      final requests = <(int, int)>[];
      final file = await download(
        item,
        read: (path, offset, length) async {
          requests.add((offset, length));
          return receipt(
            path,
            offset,
            0,
            0,
            mime: 'text/plain; charset=utf-8',
            isText: true,
          );
        },
      );
      expect(requests, [(0, 1)]);
      expect(await file.file.length(), 0);
      expect(file.mimeType, 'text/plain');
      await file.dispose();
      expect(await exports(), isEmpty);
    },
  );

  test(
    'directories, unsafe names and oversize files fail before any read',
    () async {
      for (final item in [
        entry('folder', 0, directory: true),
        entry('a.txt', maxMobileWorkspaceShareBytes + 1),
        entry('a.txt', -1),
        entry('a.txt', 1, path: '../a.txt'),
        entry('a.txt', 1, path: 'assets//a.txt'),
        entry('a.txt', 1, path: '.git/a.txt'),
        entry('a.txt', 1, path: 'assets/other.txt'),
        entry('a.txt', 1, path: r'C:\a.txt'),
        entry('a.txt:stream', 1),
        entry('.alera-mobile-export.part', 1),
        entry('CON.txt', 1),
        entry('a' * 256, 1),
      ]) {
        expect(
          canExportWorkspaceEntry(item),
          isFalse,
          reason: item.relativePath,
        );
        await expectLater(
          download(
            item,
            read: (_, _, _) async => throw TestFailure('Unexpected read'),
          ),
          throwsArgumentError,
        );
      }
      expect(await exports(), isEmpty);
    },
  );

  test('bad paths, offsets, length, totals, MIME and byte values leave no partial file', () async {
    const size = 20;
    final item = entry('a.bin', size);
    final invalid = [
      receipt(item.relativePath, 0, size, size, responsePath: 'other.bin'),
      receipt(item.relativePath, 0, size, size, responseOffset: 1),
      receipt(item.relativePath, 0, size, size, responseNext: size - 1),
      receipt(item.relativePath, 0, size, size, responseTotal: size + 1),
      receipt(item.relativePath, 0, size, size, bytes: [0]),
      receipt(item.relativePath, 0, size, size, bytes: List.filled(size, 256)),
      receipt(item.relativePath, 0, size, size, bytes: List.filled(size, -1)),
      receipt(item.relativePath, 0, size, size, mime: ''),
      receipt(item.relativePath, 0, size, size, mime: 'x' * 257),
    ];
    for (final page in invalid) {
      await expectLater(
        download(item, read: (_, _, _) async => page),
        throwsFormatException,
      );
      expect(await exports(), isEmpty);
    }
  });

  test(
    'second page MIME or text classification changes abort the export',
    () async {
      final item = entry('a.bin', chunk + 1);
      for (final changedText in [false, true]) {
        await expectLater(
          download(
            item,
            read: (path, offset, length) async => receipt(
              path,
              offset,
              length,
              item.sizeBytes,
              mime: offset == 0 || changedText
                  ? 'application/octet-stream'
                  : 'text/plain',
              isText: offset != 0 && changedText,
            ),
          ),
          throwsFormatException,
        );
        expect(await exports(), isEmpty);
      }
    },
  );

  test('connection invalidation during read prevents publication and further reads', () async {
    final item = entry('a.bin', chunk * 3);
    var current = true;
    var reads = 0;
    await expectLater(
      download(
        item,
        current: () => current,
        read: (path, offset, count) async {
          reads++;
          if (reads == 2) current = false;
          return receipt(path, offset, count, item.sizeBytes);
        },
      ),
      throwsA(isA<WorkspaceExportCancelled>()),
    );
    expect(reads, 2);
    expect(await exports(), isEmpty);
  });

  test(
    'cancellation in final progress callback prevents atomic publication',
    () async {
      final item = entry('a.txt', 12);
      var current = true;
      await expectLater(
        download(
          item,
          current: () => current,
          progress: (_, _) => current = false,
        ),
        throwsA(isA<WorkspaceExportCancelled>()),
      );
      expect(await exports(), isEmpty);
    },
  );

  test('transport error and cancellation before first read clean up', () async {
    final item = entry('a.bin', chunk + 1);
    await expectLater(
      download(
        item,
        read: (path, offset, count) async {
          if (offset > 0) throw StateError('Disconnected');
          return receipt(path, offset, count, item.sizeBytes);
        },
      ),
      throwsStateError,
    );
    expect(await exports(), isEmpty);
    await expectLater(
      download(
        item,
        current: () => false,
        read: (_, _, _) async => throw TestFailure('Unexpected read'),
      ),
      throwsA(isA<WorkspaceExportCancelled>()),
    );
    expect(await exports(), isEmpty);
  });

  test(
    'separate exports with the same name never overwrite each other',
    () async {
      final a = await download(entry('same.bin', 10));
      final b = await download(entry('same.bin', 11));
      expect(a.file.path, isNot(b.file.path));
      expect(await a.file.length(), 10);
      expect(await b.file.length(), 11);
      await a.dispose();
      expect(await b.file.exists(), isTrue);
      await b.dispose();
      expect(await exports(), isEmpty);
    },
  );

  test('handed-off file survives disposal, is pruned after expiry, unrelated cache is preserved', () async {
    final first = await download(entry('movie.mp4', 10));
    await first.retainForHandoff();
    await first.dispose();
    expect(await first.file.exists(), isTrue);
    final marker = File(
      p.join(first.file.parent.path, '.alera-mobile-retained'),
    );
    final unrelated = File(p.join(cache().path, 'unrelated'));
    await unrelated.writeAsString('keep');
    final second = await download(entry('document.pdf', 10));
    expect(await first.file.exists(), isTrue);
    await marker.setLastModified(
      DateTime.now().subtract(const Duration(hours: 25)),
    );
    final third = await download(entry('sound.wav', 10));
    expect(await first.file.exists(), isFalse);
    expect(await second.file.exists(), isTrue);
    expect(await unrelated.readAsString(), 'keep');
    await second.dispose();
    await third.dispose();
  });

  test('cache count prevents unlimited retained exports', () async {
    await cache().create(recursive: true);
    for (var i = 0; i < 64; i++) {
      await Directory(p.join(cache().path, 'export-test-$i')).create();
    }
    await expectLater(
      download(entry('a.txt', 1)),
      throwsA(isA<WorkspaceExportCacheFull>()),
    );
    expect((await exports()).length, 64);
  });

  test('known office and media MIME, unknown safe MIME, and hostile MIME fallback', () {
    expect(
      workspaceExportMime('file.DOCX', 'application/octet-stream'),
      'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
    );
    expect(
      workspaceExportMime('track.M4A', 'application/octet-stream'),
      'audio/mp4',
    );
    expect(
      workspaceExportMime('file.unknown', 'text/plain; charset=utf-8'),
      'text/plain',
    );
    expect(
      workspaceExportMime('file.unknown', 'application/*'),
      'application/octet-stream',
    );
    expect(
      workspaceExportMime('file.unknown', 'bad\ntext/html'),
      'application/octet-stream',
    );
    expect(canExportWorkspaceEntry(entry('測試影片.mp4', 5)), isTrue);
  });
}
