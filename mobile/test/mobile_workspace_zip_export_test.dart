import 'dart:convert';
import 'dart:io';

// Use a separate decoder to check the archive bytes rather than the writer's
// own implementation. archive is already in the locked Flutter dependency graph.
// ignore: depend_on_referenced_packages
import 'package:archive/archive.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_file_export.dart';
import 'package:path/path.dart' as p;
import 'package:test/test.dart';

MobileWorkspaceDirectoryEntry item(
  String path, {
  int size = 0,
  bool folder = false,
  int? stamp = 1234,
}) => MobileWorkspaceDirectoryEntry(
  name: path.split('/').last,
  relativePath: path,
  isDirectory: folder,
  sizeBytes: size,
  modifiedAtMs: stamp,
);

class Fixture {
  final tree = <String, List<MobileWorkspaceDirectoryEntry>>{};
  final bytes = <String, List<int>>{};
  final lists = <(String, int, bool)>[];
  final reads = <(String, int, int)>[];
  void add(
    String parent,
    MobileWorkspaceDirectoryEntry entry, [
    List<int>? content,
  ]) {
    (tree[parent] ??= []).add(entry);
    if (entry.isDirectory) {
      tree[entry.relativePath] ??= [];
    } else {
      bytes[entry.relativePath] =
          content ?? List.generate(entry.sizeBytes, (i) => i % 251);
    }
  }

  Future<MobileWorkspaceDirectoryPage> list(
    String path,
    int offset,
    int limit,
    bool hidden,
  ) async {
    lists.add((path, offset, hidden));
    final eligible = tree[path]!
        .where((entry) => hidden || !entry.name.startsWith('.'))
        .toList();
    final page = eligible.skip(offset).take(limit).toList();
    return MobileWorkspaceDirectoryPage(
      items: page,
      nextOffset: offset + page.length,
      hasMore: offset + page.length < eligible.length,
    );
  }

  Future<MobileWorkspaceFileRange> read(
    String path,
    int offset,
    int length,
  ) async {
    reads.add((path, offset, length));
    final content = bytes[path]!;
    final data = content.skip(offset).take(length).toList();
    return MobileWorkspaceFileRange(
      relativePath: path,
      offset: offset,
      nextOffset: offset + data.length,
      totalBytes: content.length,
      mimeType: 'application/octet-stream',
      isText: false,
      bytes: data,
    );
  }
}

void main() {
  late Directory temp;
  late Fixture f;
  late WorkspaceZipSelection selection;
  const chunk = maxMobileWorkspaceFileRangeBytes;
  setUp(() async {
    temp = await Directory.systemTemp.createTemp('alera-zip-test-');
    f = Fixture();
    final folder = item('work/資料', folder: true);
    final file = item('work/a.bin', size: chunk * 2 + 19);
    f.add('work', folder);
    f.add('work', file);
    f.add('work', item('work/unselected.bin', size: 7));
    f.add('work/資料', item('work/資料/empty', folder: true));
    f.add('work/資料', item('work/資料/零.txt'));
    f.add('work/資料', item('work/資料/.hidden', size: 2));
    f.add('work/資料', item('work/資料/內容.txt', size: 9), utf8.encode('123456789'));
    selection = WorkspaceZipSelection(
      directory: 'work',
      roots: [folder, file],
      showHidden: false,
    );
  });
  tearDown(() async => temp.delete(recursive: true));

  Future<WorkspaceZipPlan> review({
    WorkspaceZipSelection? selected,
    WorkspaceExportList? list,
    bool Function()? current,
  }) => reviewWorkspaceZip(
    selection: selected ?? selection,
    list: list ?? f.list,
    isCurrent: current ?? () => true,
  );
  Future<WorkspaceFileExport> download(
    WorkspaceZipPlan plan, {
    WorkspaceExportRead? read,
    WorkspaceExportList? list,
    bool Function()? current,
    void Function(int, int)? progress,
  }) => downloadWorkspaceZip(
    plan: plan,
    temporaryRoot: temp,
    list: list ?? f.list,
    read: read ?? f.read,
    isCurrent: current ?? () => true,
    onProgress: progress,
  );
  Future<void> noPartial() async {
    final cache = Directory(p.join(temp.path, workspaceExportCacheName));
    if (await cache.exists()) expect(await cache.list().toList(), isEmpty);
  }

  test('review is metadata only, preserves selected roots and exact ZIP byte budget', () async {
    final plan = await review();
    expect(f.reads, isEmpty);
    expect(plan.fileCount, 3);
    expect(plan.folderCount, 2);
    expect(plan.totalBytes, chunk * 2 + 28);
    expect(plan.items.map((entry) => entry.archivePath).toSet(), {
      'a.bin',
      '資料/',
      '資料/empty/',
      '資料/零.txt',
      '資料/內容.txt',
    });
    expect(
      plan.archiveBytes,
      22 +
          plan.items.fold<int>(
            0,
            (sum, item) =>
                sum +
                76 +
                2 * utf8.encode(item.archivePath).length +
                item.entry.sizeBytes,
          ),
    );
    expect(selection.fileName, 'workspace-selection.zip');
  });

  test('independent ZIP decoder verifies CRC, original bytes, Unicode, empty files/folders and exact length', () async {
    final plan = await review();
    final progress = <(int, int)>[];
    final out = await download(
      plan,
      progress: (done, total) => progress.add((done, total)),
    );
    try {
      expect(out.mimeType, 'application/zip');
      expect(out.sizeBytes, plan.archiveBytes);
      expect(await out.file.length(), plan.archiveBytes);
      final raw = await out.file.readAsBytes();
      final zip = ZipDecoder().decodeBytes(raw, verify: true);
      expect(
        zip.files.map((file) => file.name).toSet(),
        plan.items.map((item) => item.archivePath).toSet(),
      );
      for (final row in plan.items) {
        final file = zip.files.singleWhere(
          (file) => file.name == row.archivePath,
        );
        expect(file.isFile, !row.entry.isDirectory);
        if (file.isFile) expect(file.content, f.bytes[row.entry.relativePath]);
      }
      expect(f.reads.where((r) => r.$1 == 'work/a.bin'), [
        ('work/a.bin', 0, chunk),
        ('work/a.bin', chunk, chunk),
        ('work/a.bin', chunk * 2, 19),
      ]);
      expect(f.reads, contains(('work/資料/零.txt', 0, 1)));
      expect(
        f.reads.any(
          (r) => r.$1.contains('unselected') || r.$1.contains('.hidden'),
        ),
        isFalse,
      );
      expect(progress.last, (plan.totalBytes, plan.totalBytes));
      expect(f.lists.where((r) => r.$1 == 'work').length, 3);
      expect(
        await out.file.parent.list().map((e) => p.basename(e.path)).toList(),
        [selection.fileName],
      );
    } finally {
      await out.dispose();
    }
    await noPartial();
  });

  test(
    'folder-only export retains empty folders and single-root name',
    () async {
      final folder = item('work/資料/empty', folder: true);
      final selected = WorkspaceZipSelection(
        directory: 'work/資料',
        roots: [folder],
        showHidden: false,
      );
      final plan = await review(selected: selected);
      final out = await download(plan);
      expect(out.file.path.endsWith('empty.zip'), isTrue);
      final zip = ZipDecoder().decodeBytes(
        await out.file.readAsBytes(),
        verify: true,
      );
      expect(zip.files.single.name, 'empty/');
      expect(zip.files.single.isFile, isFalse);
      expect(f.reads, isEmpty);
      await out.dispose();
    },
  );

  test('hidden setting is frozen and applies recursively', () async {
    final selected = WorkspaceZipSelection(
      directory: 'work',
      roots: selection.roots,
      showHidden: true,
    );
    final plan = await review(selected: selected);
    expect(plan.items.any((e) => e.archivePath == '資料/.hidden'), isTrue);
    expect(f.lists.every((r) => r.$3), isTrue);
  });

  test('selected root stamp, size, removal and type changes invalidate before download', () async {
    final plan = await review();
    f.tree['work']![1] = item('work/a.bin', size: chunk * 2 + 19, stamp: 9999);
    await expectLater(download(plan), throwsA(isA<WorkspaceZipChanged>()));
    expect(f.reads, isEmpty);
    await noPartial();
  });

  test(
    'new descendant after review aborts before reading any source file',
    () async {
      final plan = await review();
      f.add('work/資料', item('work/資料/new.txt', size: 2));
      await expectLater(download(plan), throwsA(isA<WorkspaceZipChanged>()));
      expect(f.reads, isEmpty);
      await noPartial();
    },
  );

  test('post-transfer membership change rejects completed archive and removes cache', () async {
    final plan = await review();
    var changed = false;
    await expectLater(
      download(
        plan,
        read: (path, offset, length) async {
          final range = await f.read(path, offset, length);
          if (!changed) {
            changed = true;
            f.add('work/資料', item('work/資料/new.txt', size: 1));
          }
          return range;
        },
      ),
      throwsA(isA<WorkspaceZipChanged>()),
    );
    expect(f.reads, isNotEmpty);
    await noPartial();
  });

  test('bad ranges abort entire archive, never publish partial file', () async {
    final plan = await review();
    await expectLater(
      download(
        plan,
        read: (path, offset, length) async {
          final r = await f.read(path, offset, length);
          return MobileWorkspaceFileRange(
            relativePath: 'other.bin',
            offset: r.offset,
            nextOffset: r.nextOffset,
            totalBytes: r.totalBytes,
            mimeType: r.mimeType,
            isText: r.isText,
            bytes: r.bytes,
          );
        },
      ),
      throwsFormatException,
    );
    await noPartial();
  });

  test(
    'cancellation during read, review and final progress prevents publication',
    () async {
      final plan = await review();
      var current = true;
      await expectLater(
        download(
          plan,
          current: () => current,
          read: (path, offset, length) async {
            final result = await f.read(path, offset, length);
            current = false;
            return result;
          },
        ),
        throwsA(isA<WorkspaceExportCancelled>()),
      );
      await noPartial();
      await expectLater(
        review(current: () => false),
        throwsA(isA<WorkspaceExportCancelled>()),
      );
      current = true;
      await expectLater(
        download(
          plan,
          current: () => current,
          progress: (done, total) {
            if (done == total) current = false;
          },
        ),
        throwsA(isA<WorkspaceExportCancelled>()),
      );
      await noPartial();
    },
  );

  test(
    'unsafe selection, path escapes and case collisions fail closed',
    () async {
      for (final path in [
        'work/../a.bin',
        'work/.git',
        'work/CON.txt',
        'work/.alera-mobile-x',
        'work/evil:stream',
        'work/other/a.bin',
      ]) {
        expect(
          canZipWorkspaceSelection('work', [item(path)], true),
          isFalse,
          reason: path,
        );
      }
      f.add('work/資料', item('work/資料/Case.txt'));
      f.add('work/資料', item('work/資料/case.txt'));
      await expectLater(review(), throwsFormatException);
      expect(f.reads, isEmpty);
    },
  );

  test(
    'invalid pagination and wrong child path fail review without source reads',
    () async {
      await expectLater(
        review(
          list: (path, offset, limit, hidden) async =>
              MobileWorkspaceDirectoryPage(
                items: [],
                nextOffset: offset,
                hasMore: true,
              ),
        ),
        throwsFormatException,
      );
      await expectLater(
        review(
          list: (path, offset, limit, hidden) async {
            if (path == 'work/資料') {
              return MobileWorkspaceDirectoryPage(
                items: [item('outside.txt')],
                nextOffset: 1,
                hasMore: false,
              );
            }
            return f.list(path, offset, limit, hidden);
          },
        ),
        throwsFormatException,
      );
      expect(f.reads, isEmpty);
    },
  );

  test(
    'entry count, folder count, depth and complete ZIP size are bounded',
    () async {
      final oversized = item('work/large', size: maxMobileWorkspaceShareBytes);
      f.tree['work']!.add(oversized);
      final large = WorkspaceZipSelection(
        directory: 'work',
        roots: [oversized],
        showHidden: false,
      );
      await expectLater(
        review(selected: large),
        throwsA(isA<WorkspaceZipLimit>()),
      );
      final folder = selection.roots.first;
      final only = WorkspaceZipSelection(
        directory: 'work',
        roots: [folder],
        showHidden: false,
      );
      f.tree[folder.relativePath] = List.generate(
        maxWorkspaceZipEntries + 1,
        (i) => item('${folder.relativePath}/f$i'),
      );
      await expectLater(
        review(selected: only),
        throwsA(isA<WorkspaceZipLimit>()),
      );
      f.tree[folder.relativePath] = [];
      for (var i = 0; i < maxWorkspaceZipFolders; i++) {
        f.add(
          folder.relativePath,
          item('${folder.relativePath}/d$i', folder: true),
        );
      }
      await expectLater(
        review(selected: only),
        throwsA(isA<WorkspaceZipLimit>()),
      );
      f.tree[folder.relativePath] = [];
      var path = folder.relativePath;
      for (var i = 0; i < maxWorkspaceZipDepth; i++) {
        final child = '$path/d$i';
        f.add(path, item(child, folder: true));
        path = child;
      }
      await expectLater(
        review(selected: only),
        throwsA(isA<WorkspaceZipLimit>()),
      );
      expect(f.reads, isEmpty);
    },
  );

  test(
    'review handles paginated descendants with no duplicate paths',
    () async {
      final root = selection.roots.first;
      f.tree[root.relativePath] = [];
      for (var i = 0; i < 401; i++) {
        f.add(root.relativePath, item('${root.relativePath}/f$i'));
      }
      final plan = await review(
        selected: WorkspaceZipSelection(
          directory: 'work',
          roots: [root],
          showHidden: false,
        ),
      );
      expect(plan.fileCount, 401);
      expect(f.lists.where((r) => r.$1 == root.relativePath).map((r) => r.$2), [
        0,
        200,
        400,
      ]);
    },
  );
}
