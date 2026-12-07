import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math' as math;

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename.dart';
import 'package:path/path.dart' as p;

const workspaceExportCacheName = 'alera-workspace-exports';
const maxWorkspaceExportCacheBytes = 1024 * 1024 * 1024;
const workspaceExportRetention = Duration(hours: 24);
const _partialName = '.alera-mobile-export.part';
const _retainedName = '.alera-mobile-retained';
const _maxCacheDirectories = 64;
final _active = <String, int>{};
final _cacheTails = <String, Future<void>>{};

typedef WorkspaceExportRead = Future<MobileWorkspaceFileRange> Function(
  String path,
  int offset,
  int length,
);

bool canExportWorkspaceEntry(MobileWorkspaceDirectoryEntry entry) {
  final path = entry.relativePath;
  final parts = path.split('/');
  return !entry.isDirectory &&
      mobileWorkspaceFileCanShare(entry.sizeBytes) &&
      path.length <= 4096 &&
      parts.last == entry.name &&
      utf8.encode(entry.name).length <= 255 &&
      parts.every(isSafeMobileWorkspaceFileName);
}

class WorkspaceExportCancelled implements Exception {
  const WorkspaceExportCancelled();
}

class WorkspaceExportCacheFull implements Exception {
  const WorkspaceExportCacheFull();
}

/// Serialize cache reservations within the mobile UI isolate. Active transfers
/// reserve their entire expected size, not just the bytes already written.
Future<T> _serialized<T>(String root, Future<T> Function() operation) async {
  final previous = _cacheTails[root];
  final done = Completer<void>.sync();
  final ticket = done.future;
  _cacheTails[root] = ticket;
  try {
    if (previous != null) await previous;
    return await operation();
  } finally {
    if (identical(_cacheTails[root], ticket)) _cacheTails.remove(root);
    done.complete();
  }
}

Future<void> _removeDirectory(Directory directory) async {
  try {
    await directory.delete(recursive: true);
  } on PathNotFoundException {
    // Already removed or reclaimed by the OS.
  }
}

Future<Directory> _reserve(Directory temporaryRoot, int size) => _serialized(
  p.join(temporaryRoot.path, workspaceExportCacheName),
  () async {
    final root = Directory(
      p.join(temporaryRoot.path, workspaceExportCacheName),
    );
    final kind = await FileSystemEntity.type(root.path, followLinks: false);
    if (kind != FileSystemEntityType.notFound &&
        kind != FileSystemEntityType.directory) {
      throw const FileSystemException('Invalid export cache directory.');
    }
    await root.create(recursive: true);
    var used = 0;
    var count = 0;
    final now = DateTime.now();
    await for (final item in root.list(followLinks: false)) {
      if (item is! Directory || !p.basename(item.path).startsWith('export-')) {
        continue;
      }
      final reserved = _active[item.path];
      if (reserved != null) {
        used += reserved;
        count++;
        continue;
      }
      final stamp = File(p.join(item.path, _retainedName));
      final retained =
          await FileSystemEntity.type(stamp.path, followLinks: false) ==
          FileSystemEntityType.file;
      final modified = retained
          ? await stamp.lastModified()
          : (await item.stat()).modified;
      if (now.difference(modified) >= workspaceExportRetention) {
        try {
          await _removeDirectory(item);
          continue;
        } on FileSystemException {
          // Include an unremovable export in the cache budget.
        }
      }
      count++;
      await for (final child in item.list(followLinks: false)) {
        if (child is File) used += await child.length();
      }
    }
    if (count >= _maxCacheDirectories ||
        used + size > maxWorkspaceExportCacheBytes) {
      throw const WorkspaceExportCacheFull();
    }
    final directory = await root.createTemp('export-');
    _active[directory.path] = size;
    return directory;
  },
);

/// A complete, private local copy. External applications may read a handed-off
/// file after their chooser closes, so keep those exports for 24 hours or until
/// the OS reclaims its cache; unshared exports are removed when the route ends.
class WorkspaceFileExport {
  WorkspaceFileExport._(this.file, this.mimeType, this.sizeBytes);

  final File file;
  final String mimeType;
  final int sizeBytes;
  bool _retained = false;
  bool _disposed = false;

  Future<void> retainForHandoff() async {
    if (_disposed) throw StateError('Export has been retired.');
    if (!await file.exists() || await file.length() != sizeBytes) {
      throw StateError('The local export is no longer complete.');
    }
    final marker = File(p.join(file.parent.path, _retainedName));
    await marker.writeAsString('', flush: true);
    await marker.setLastModified(DateTime.now());
    _retained = true;
  }

  Future<void> dispose() async {
    if (_disposed) return;
    _disposed = true;
    await _serialized(file.parent.parent.path, () async {
      try {
        if (!_retained) await _removeDirectory(file.parent);
      } finally {
        _active.remove(file.parent.path);
      }
    });
  }
}

/// Prefer a known filename type for office documents and other common files.
/// Only pass a single syntactically valid MIME type to the platform; never
/// accept arbitrary intent metadata or a wildcard from the Host.
String workspaceExportMime(String name, String reported) {
  final extension = p.extension(name).toLowerCase();
  final known =
      <String, String>{
        '.doc': 'application/msword',
        '.docx': 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
        '.xls': 'application/vnd.ms-excel',
        '.xlsx':
            'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
        '.ppt': 'application/vnd.ms-powerpoint',
        '.pptx': 'application/vnd.openxmlformats-officedocument.presentationml.presentation',
        '.pdf': 'application/pdf',
        '.zip': 'application/zip',
        '.csv': 'text/csv',
        '.txt': 'text/plain',
        '.md': 'text/markdown',
        '.json': 'application/json',
        '.html': 'text/html',
        '.png': 'image/png',
        '.jpg': 'image/jpeg',
        '.jpeg': 'image/jpeg',
        '.gif': 'image/gif',
        '.webp': 'image/webp',
      }[extension] ??
      workspaceMediaPreviewMime(name);
  if (known != null) return known;
  final mime = reported.split(';').first.trim().toLowerCase();
  return RegExp(
        r'^[a-z0-9][a-z0-9!#$&^_.+-]{0,62}/[a-z0-9][a-z0-9!#$&^_.+-]{0,126}$',
      ).hasMatch(mime)
      ? mime
      : 'application/octet-stream';
}

/// Read exact, bounded slices from the authenticated, listing-scoped client.
/// A zero-byte file still requires an actual Host receipt. No preview, partial
/// file, malformed response, or retired connection is published as an export.
/// Legacy range reads do not prove same-size source content is immutable.
Future<WorkspaceFileExport> downloadWorkspaceFileExport({
  required MobileWorkspaceDirectoryEntry entry,
  required Directory temporaryRoot,
  required WorkspaceExportRead read,
  required bool Function() isCurrent,
  void Function(int received, int total)? onProgress,
}) async {
  if (!canExportWorkspaceEntry(entry)) {
    throw ArgumentError('File is not eligible for local export.');
  }
  void ensureCurrent() {
    if (!isCurrent()) throw const WorkspaceExportCancelled();
  }

  ensureCurrent();
  final directory = await _reserve(temporaryRoot, entry.sizeBytes);
  RandomAccessFile? writer;
  var published = false;
  try {
    ensureCurrent();
    final partial = File(p.join(directory.path, _partialName));
    writer = await partial.open(mode: FileMode.write);
    var offset = 0;
    String? mime;
    bool? text;
    // A do/while verifies a real empty file rather than trusting the listing.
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
      await writer.writeFrom(page.bytes);
      ensureCurrent();
      offset = page.nextOffset;
      onProgress?.call(offset, entry.sizeBytes);
    } while (offset < entry.sizeBytes);
    await writer.flush();
    await writer.close();
    writer = null;
    ensureCurrent();
    if (await partial.length() != entry.sizeBytes) {
      throw const FormatException('Downloaded file size mismatch.');
    }
    ensureCurrent();
    final file = await partial.rename(p.join(directory.path, entry.name));
    ensureCurrent();
    published = true;
    return WorkspaceFileExport._(
      file,
      workspaceExportMime(entry.name, mime),
      entry.sizeBytes,
    );
  } finally {
    try {
      await writer?.close();
    } finally {
      if (!published) {
        await _serialized(directory.parent.path, () async {
          try {
            await _removeDirectory(directory);
          } finally {
            _active.remove(directory.path);
          }
        });
      }
    }
  }
}
