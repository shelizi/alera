part of 'mobile_workspace_file_export.dart';

const maxWorkspaceZipRoots = 50;
const maxWorkspaceZipEntries = 1024;
const maxWorkspaceZipFolders = 128;
const maxWorkspaceZipDepth = 24;
const _maxZipListingRequests = 256;
const _zipPageSize = 200;
const _maxZipParentEntries = 10000;

typedef WorkspaceExportList = Future<MobileWorkspaceDirectoryPage> Function(
  String directory,
  int offset,
  int limit,
  bool showHidden,
);

class WorkspaceZipLimit implements Exception {
  const WorkspaceZipLimit();
}

class WorkspaceZipChanged implements Exception {
  const WorkspaceZipChanged();
}

bool _zipSafePath(String path) =>
    path.isNotEmpty &&
    utf8.encode(path).length <= 4096 &&
    path
        .split('/')
        .every(
          (name) =>
              isSafeMobileWorkspaceFileName(name) &&
              !name.contains('\uFFFD') &&
              utf8.encode(name).length <= 255,
        );

bool _zipEntryValid(
  MobileWorkspaceDirectoryEntry entry,
  String parent,
  bool showHidden,
) =>
    _zipSafePath(entry.relativePath) &&
    entry.relativePath ==
        (parent.isEmpty ? entry.name : '$parent/${entry.name}') &&
    (showHidden || !entry.name.startsWith('.')) &&
    (entry.isDirectory
        ? entry.sizeBytes == 0
        : canExportWorkspaceEntry(entry)) &&
    (entry.modifiedAtMs == null ||
        (entry.modifiedAtMs! >= 0 && entry.modifiedAtMs! <= 8640000000000000));

bool canZipWorkspaceSelection(
  String directory,
  List<MobileWorkspaceDirectoryEntry> roots,
  bool showHidden,
) {
  if (directory.isNotEmpty && !_zipSafePath(directory)) return false;
  if (roots.isEmpty ||
      roots.length > maxWorkspaceZipRoots ||
      roots.any((entry) => !_zipEntryValid(entry, directory, showHidden))) {
    return false;
  }
  if (roots.map((e) => e.relativePath.toLowerCase()).toSet().length !=
      roots.length) {
    return false;
  }
  return roots.fold<int>(0, (sum, entry) => sum + entry.sizeBytes) <=
      maxMobileWorkspaceShareBytes;
}

/// Freeze only the explicit direct children selected in the Explorer.
class WorkspaceZipSelection {
  WorkspaceZipSelection({
    required this.directory,
    required List<MobileWorkspaceDirectoryEntry> roots,
    required this.showHidden,
  }) : roots = List.unmodifiable(roots) {
    if (!canZipWorkspaceSelection(directory, this.roots, showHidden)) {
      throw ArgumentError('Invalid ZIP selection.');
    }
  }

  final String directory;
  final List<MobileWorkspaceDirectoryEntry> roots;
  final bool showHidden;

  String get fileName {
    if (roots.length == 1) {
      final name = '${roots.single.name}.zip';
      if (utf8.encode(name).length <= 255 &&
          isSafeMobileWorkspaceFileName(name)) {
        return name;
      }
    }
    return 'workspace-selection.zip';
  }
}

class WorkspaceZipItem {
  const WorkspaceZipItem._(this.entry, this.archivePath);
  final MobileWorkspaceDirectoryEntry entry;
  final String archivePath;
}

class WorkspaceZipPlan {
  WorkspaceZipPlan._(
    this.selection,
    List<WorkspaceZipItem> items,
    this.totalBytes,
    this.archiveBytes,
  ) : items = List.unmodifiable(items);
  final WorkspaceZipSelection selection;
  final List<WorkspaceZipItem> items;
  final int totalBytes;
  final int archiveBytes;
  int get folderCount => items.where((item) => item.entry.isDirectory).length;
  int get fileCount => items.length - folderCount;

  bool _matches(WorkspaceZipPlan other) {
    if (other.selection != selection ||
        items.length != other.items.length ||
        totalBytes != other.totalBytes ||
        archiveBytes != other.archiveBytes) {
      return false;
    }
    for (var i = 0; i < items.length; i++) {
      if (items[i].archivePath != other.items[i].archivePath ||
          !_sameZipEntry(items[i].entry, other.items[i].entry)) {
        return false;
      }
    }
    return true;
  }
}

bool _sameZipEntry(
  MobileWorkspaceDirectoryEntry a,
  MobileWorkspaceDirectoryEntry b,
) =>
    a.name == b.name &&
    a.relativePath == b.relativePath &&
    a.isDirectory == b.isDirectory &&
    a.sizeBytes == b.sizeBytes &&
    a.modifiedAtMs == b.modifiedAtMs;

/// Enumerate only entries eligible in the Host's read-only directory browser.
/// The visible/hidden policy is frozen at selection time. No file bytes are read.
Future<WorkspaceZipPlan> reviewWorkspaceZip({
  required WorkspaceZipSelection selection,
  required WorkspaceExportList list,
  required bool Function() isCurrent,
  void Function(int entries)? onProgress,
}) async {
  final clock = Stopwatch()..start();
  var requests = 0;
  var folders = 0;
  var totalBytes = 0;
  var archiveBytes = 22; // End of central directory.
  final items = <WorkspaceZipItem>[];
  final paths = <String>{};
  final prefix = selection.directory.isEmpty ? '' : '${selection.directory}/';
  void ensureCurrent() {
    if (!isCurrent()) throw const WorkspaceExportCancelled();
    if (clock.elapsed > const Duration(minutes: 2)) {
      throw const WorkspaceZipLimit();
    }
  }

  Future<void> scan(
    String directory,
    void Function(MobileWorkspaceDirectoryEntry) accept, {
    required bool parent,
  }) async {
    final seen = <String>{};
    var offset = 0;
    while (true) {
      ensureCurrent();
      if (++requests > _maxZipListingRequests) throw const WorkspaceZipLimit();
      final page = await list(
        directory,
        offset,
        _zipPageSize,
        selection.showHidden,
      ).timeout(const Duration(seconds: 30));
      ensureCurrent();
      if (page.items.length > _zipPageSize ||
          page.nextOffset != offset + page.items.length ||
          (page.hasMore && page.items.isEmpty)) {
        throw const FormatException('Invalid or incomplete directory page.');
      }
      if (page.nextOffset >
          (parent ? _maxZipParentEntries : maxWorkspaceZipEntries)) {
        throw const WorkspaceZipLimit();
      }
      for (final entry in page.items) {
        final expected = directory.isEmpty
            ? entry.name
            : '$directory/${entry.name}';
        if (entry.name.isEmpty ||
            entry.name.contains('/') ||
            entry.name.contains(r'\') ||
            entry.relativePath != expected ||
            !seen.add(entry.relativePath) ||
            (!selection.showHidden && entry.name.startsWith('.'))) {
          throw const FormatException('Unexpected directory entry.');
        }
        accept(entry);
      }
      offset = page.nextOffset;
      if (!page.hasMore) return;
    }
  }

  void add(MobileWorkspaceDirectoryEntry entry, String parent, int depth) {
    ensureCurrent();
    if (depth > maxWorkspaceZipDepth ||
        items.length >= maxWorkspaceZipEntries ||
        (entry.isDirectory && ++folders > maxWorkspaceZipFolders)) {
      throw const WorkspaceZipLimit();
    }
    if (!_zipEntryValid(entry, parent, selection.showHidden) ||
        !entry.relativePath.startsWith(prefix)) {
      throw const FormatException('Unsafe or unsupported archive entry.');
    }
    final relative = entry.relativePath.substring(prefix.length);
    if (!paths.add(relative.toLowerCase())) {
      throw const FormatException('Archive names collide.');
    }
    final name = entry.isDirectory ? '$relative/' : relative;
    final nameLength = utf8.encode(name).length;
    totalBytes += entry.sizeBytes;
    archiveBytes += 30 + nameLength + entry.sizeBytes + 46 + nameLength;
    if (archiveBytes > maxMobileWorkspaceShareBytes) {
      throw const WorkspaceZipLimit();
    }
    items.add(WorkspaceZipItem._(entry, name));
    onProgress?.call(items.length);
  }

  final selected = {
    for (final root in selection.roots) root.relativePath: root,
  };
  final found = <MobileWorkspaceDirectoryEntry>[];
  await scan(selection.directory, (entry) {
    final original = selected[entry.relativePath];
    if (original != null) {
      if (!_sameZipEntry(entry, original)) throw const WorkspaceZipChanged();
      found.add(entry);
    }
  }, parent: true);
  if (found.length != selected.length) throw const WorkspaceZipChanged();
  for (final root in found) {
    add(root, selection.directory, 1);
  }
  // A breadth-first queue of bounded, already verified directory entries.
  // Never traverse a caller-supplied child path that did not come from a page.
  for (var i = 0; i < items.length; i++) {
    final item = items[i];
    if (!item.entry.isDirectory) continue;
    final directory = item.entry.relativePath;
    final depth = directory.substring(prefix.length).split('/').length;
    await scan(
      directory,
      (entry) => add(entry, directory, depth + 1),
      parent: false,
    );
  }
  ensureCurrent();
  items.sort((a, b) => a.archivePath.compareTo(b.archivePath));
  return WorkspaceZipPlan._(selection, items, totalBytes, archiveBytes);
}

final _zipCrcTable = List<int>.generate(256, (index) {
  var value = index;
  for (var bit = 0; bit < 8; bit++) {
    value = (value & 1) != 0 ? (value >>> 1) ^ 0xedb88320 : value >>> 1;
  }
  return value;
}, growable: false);

class _ZipCentralEntry {
  const _ZipCentralEntry(
    this.item,
    this.name,
    this.offset,
    this.crc,
    this.date,
    this.time,
  );
  final WorkspaceZipItem item;
  final Uint8List name;
  final int offset;
  final int crc;
  final int date;
  final int time;
}

(int, int) _zipTimestamp(int? stamp) {
  final time = stamp == null
      ? DateTime.utc(1980, 1, 1)
      : DateTime.fromMillisecondsSinceEpoch(stamp, isUtc: true);
  final safe = time.year < 1980
      ? DateTime.utc(1980, 1, 1)
      : time.year > 2107
      ? DateTime.utc(2107, 12, 31, 23, 59, 58)
      : time;
  return (
    ((safe.year - 1980) << 9) | (safe.month << 5) | safe.day,
    (safe.hour << 11) | (safe.minute << 5) | (safe.second ~/ 2),
  );
}

ByteData _localZipHeader(int size, int date, int time, int nameLength) =>
    ByteData(30)
      ..setUint32(0, 0x04034b50, Endian.little)
      ..setUint16(4, 20, Endian.little)
      ..setUint16(
        6,
        0x0800,
        Endian.little,
      ) // UTF-8 names, stored method, no encryption.
      ..setUint16(10, time, Endian.little)
      ..setUint16(12, date, Endian.little)
      ..setUint32(18, size, Endian.little)
      ..setUint32(22, size, Endian.little)
      ..setUint16(26, nameLength, Endian.little);

ByteData _centralZipHeader(_ZipCentralEntry row) {
  final directory = row.item.entry.isDirectory;
  final size = row.item.entry.sizeBytes;
  return ByteData(46)
    ..setUint32(0, 0x02014b50, Endian.little)
    ..setUint16(4, 0x0314, Endian.little) // Unix creator, ZIP 2.0.
    ..setUint16(6, 20, Endian.little)
    ..setUint16(8, 0x0800, Endian.little)
    ..setUint16(12, row.time, Endian.little)
    ..setUint16(14, row.date, Endian.little)
    ..setUint32(16, row.crc, Endian.little)
    ..setUint32(20, size, Endian.little)
    ..setUint32(24, size, Endian.little)
    ..setUint16(28, row.name.length, Endian.little)
    ..setUint32(38, directory ? 0x41ed0010 : 0x81a40000, Endian.little)
    ..setUint32(42, row.offset, Endian.little);
}

/// Write an ordinary ZIP32 (STORE method). File data is streamed straight into
/// one private archive; each header's CRC32 is backpatched after its exact
/// range reads. No whole-file buffer, extra disk copy, executable, or upload.
/// Re-review the eligible tree both before and after transfer. This detects
/// observed membership/size/stamp changes, not every same-size source mutation.
Future<WorkspaceFileExport> downloadWorkspaceZip({
  required WorkspaceZipPlan plan,
  required Directory temporaryRoot,
  required WorkspaceExportList list,
  required WorkspaceExportRead read,
  required bool Function() isCurrent,
  void Function(int received, int total)? onProgress,
  void Function(String archivePath, int complete, int count)? onEntry,
}) async {
  void ensureCurrent() {
    if (!isCurrent()) throw const WorkspaceExportCancelled();
  }

  Future<void> verify() async {
    final fresh = await reviewWorkspaceZip(
      selection: plan.selection,
      list: list,
      isCurrent: isCurrent,
    );
    if (!plan._matches(fresh)) throw const WorkspaceZipChanged();
  }

  ensureCurrent();
  await verify();
  return _writeWorkspaceExport(
    fileName: plan.selection.fileName,
    expectedSize: plan.archiveBytes,
    temporaryRoot: temporaryRoot,
    isCurrent: isCurrent,
    write: (writer) async {
      final central = <_ZipCentralEntry>[];
      var received = 0;
      Future<void> header(ByteData data) async {
        await writer.writeFrom(data.buffer.asUint8List());
      }

      for (final item in plan.items) {
        ensureCurrent();
        onEntry?.call(item.archivePath, central.length, plan.items.length);
        ensureCurrent();
        final name = Uint8List.fromList(utf8.encode(item.archivePath));
        final (date, time) = _zipTimestamp(item.entry.modifiedAtMs);
        final offset = await writer.position();
        await header(
          _localZipHeader(item.entry.sizeBytes, date, time, name.length),
        );
        await writer.writeFrom(name);
        var crc = 0xffffffff;
        if (!item.entry.isDirectory) {
          await _streamWorkspaceExportEntry(
            entry: item.entry,
            read: read,
            isCurrent: isCurrent,
            write: (bytes) async {
              for (final byte in bytes) {
                crc = _zipCrcTable[(crc ^ byte) & 0xff] ^ (crc >>> 8);
              }
              await writer.writeFrom(bytes);
              received += bytes.length;
              onProgress?.call(received, plan.totalBytes);
            },
          );
        }
        ensureCurrent();
        crc ^= 0xffffffff;
        final end = await writer.position();
        await writer.setPosition(offset + 14);
        await header(ByteData(4)..setUint32(0, crc, Endian.little));
        await writer.setPosition(end);
        central.add(_ZipCentralEntry(item, name, offset, crc, date, time));
      }
      ensureCurrent();
      final centralOffset = await writer.position();
      for (final row in central) {
        ensureCurrent();
        await header(_centralZipHeader(row));
        await writer.writeFrom(row.name);
      }
      final centralEnd = await writer.position();
      await header(
        ByteData(22)
          ..setUint32(0, 0x06054b50, Endian.little)
          ..setUint16(8, central.length, Endian.little)
          ..setUint16(10, central.length, Endian.little)
          ..setUint32(12, centralEnd - centralOffset, Endian.little)
          ..setUint32(16, centralOffset, Endian.little),
      );
      if (received != plan.totalBytes ||
          await writer.position() != plan.archiveBytes) {
        throw const FormatException('Archive length changed.');
      }
      onEntry?.call('', central.length, central.length);
      ensureCurrent();
      await verify();
      ensureCurrent();
      return 'application/zip';
    },
  );
}

/// One validated range stream is shared by the single-file and ZIP writers.
Future<String> _streamWorkspaceExportEntry({
  required MobileWorkspaceDirectoryEntry entry,
  required WorkspaceExportRead read,
  required bool Function() isCurrent,
  required Future<void> Function(List<int>) write,
  void Function(int received, int total)? onProgress,
}) async {
  void ensureCurrent() {
    if (!isCurrent()) throw const WorkspaceExportCancelled();
  }

  var offset = 0;
  String? mime;
  bool? text;
  do {
    ensureCurrent();
    final expected = math.min(
      maxMobileWorkspaceFileRangeBytes,
      entry.sizeBytes - offset,
    );
    final page = await read(
      entry.relativePath,
      offset,
      math.max(1, expected),
    ).timeout(const Duration(seconds: 30));
    ensureCurrent();
    if (page.relativePath != entry.relativePath ||
        page.offset != offset ||
        page.totalBytes != entry.sizeBytes ||
        page.bytes.length != expected ||
        page.nextOffset != offset + expected ||
        page.mimeType.isEmpty ||
        page.mimeType.length > 256 ||
        (mime != null && page.mimeType != mime) ||
        (text != null && page.isText != text) ||
        page.bytes.any((byte) => byte < 0 || byte > 255)) {
      throw const FormatException('Invalid or changed workspace file range.');
    }
    mime = page.mimeType;
    text = page.isText;
    await write(page.bytes);
    ensureCurrent();
    offset = page.nextOffset;
    onProgress?.call(offset, entry.sizeBytes);
  } while (offset < entry.sizeBytes);
  ensureCurrent();
  return mime;
}
