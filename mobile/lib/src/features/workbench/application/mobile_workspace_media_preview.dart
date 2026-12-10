import 'dart:io';
import 'dart:math' as math;

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';

const maxWorkspaceMediaPreviewBytes = 16 * 1024 * 1024;
const maxWorkspaceMediaStreamBytes = 1024 * 1024 * 1024;

enum WorkspaceMediaFormat {
  mp3('mp3', 'audio/mpeg'),
  m4a('m4a', 'audio/mp4'),
  wav('wav', 'audio/wav'),
  ogg('ogg', 'audio/ogg'),
  flac('flac', 'audio/flac'),
  mp4('mp4', 'video/mp4', video: true),
  webm('webm', 'video/webm', video: true);

  WorkspaceMediaFormat(this.extension, this.mimeType, {this.video = false});
  final String extension;
  final String mimeType;
  final bool video;

  static WorkspaceMediaFormat? forPath(String path) {
    final name = path.split('/').last;
    final dot = name.lastIndexOf('.');
    if (dot <= 0) return null;
    final extension = name.substring(dot + 1).toLowerCase();
    for (final format in values) {
      if (format.extension == extension) return format;
    }
    return null;
  }

  bool acceptsMime(String mime) =>
      mime == mimeType || mime == 'application/octet-stream';

  bool matchesHeader(List<int> bytes) {
    bool at(int offset, List<int> signature) =>
        bytes.length >= offset + signature.length &&
        List.generate(
          signature.length,
          (i) => bytes[offset + i] == signature[i],
        ).every((match) => match);
    return switch (this) {
      mp3 =>
        at(0, [73, 68, 51]) ||
            (bytes.length >= 4 &&
                bytes[0] == 255 &&
                bytes[1] & 0xe0 == 0xe0 &&
                bytes[1] & 0x18 != 0x08 &&
                bytes[1] & 0x06 != 0),
      wav => at(0, [82, 73, 70, 70]) && at(8, [87, 65, 86, 69]),
      ogg => at(0, [79, 103, 103, 83]),
      flac => at(0, [102, 76, 97, 67]),
      m4a || mp4 => at(4, [102, 116, 121, 112]),
      webm => at(0, [26, 69, 223, 163]),
    };
  }
}

class WorkspaceMediaPreview {
  WorkspaceMediaPreview._(this.file, this.format);
  final File file;
  final WorkspaceMediaFormat format;

  /// The directory is unique to this preview, not derived from a remote path.
  Future<void> dispose() async {
    try {
      await file.parent.delete(recursive: true);
    } on PathNotFoundException {
      // Already cleaned up.
    }
  }
}

typedef WorkspaceMediaRead = Future<MobileWorkspaceFileRange> Function(
  String path,
  int offset,
  int length,
);

/// Validate an exact, bounded range for either local or streaming playback.
/// The legacy range protocol cannot guarantee an immutable same-size file.
void validateWorkspaceMediaRange({
  required MobileWorkspaceDirectoryEntry entry,
  required WorkspaceMediaFormat format,
  required MobileWorkspaceFileRange page,
  required int offset,
  required int length,
  String? previousMime,
}) {
  if (offset < 0 ||
      length <= 0 ||
      length > maxMobileWorkspaceFileRangeBytes ||
      page.relativePath != entry.relativePath ||
      page.totalBytes != entry.sizeBytes ||
      page.offset != offset ||
      page.bytes.length != length ||
      page.nextOffset != offset + length ||
      page.nextOffset > entry.sizeBytes ||
      page.isText ||
      !format.acceptsMime(page.mimeType) ||
      (previousMime != null && previousMime != page.mimeType) ||
      page.bytes.any((byte) => byte < 0 || byte > 255) ||
      (offset == 0 && !format.matchesHeader(page.bytes))) {
    throw const FormatException('Invalid or changed workspace media.');
  }
}

/// Download only after explicit user activation. Validate each bounded range
/// and the container signature; never hand a remote URL to a media player.
/// The range protocol does not prove a same-size source stayed immutable.
Future<WorkspaceMediaPreview> downloadWorkspaceMediaPreview({
  required MobileWorkspaceDirectoryEntry entry,
  required Directory temporaryRoot,
  required WorkspaceMediaRead read,
  required bool Function() isCurrent,
  void Function(int received, int total)? onProgress,
  int maxBytes = maxWorkspaceMediaPreviewBytes,
}) async {
  final format = WorkspaceMediaFormat.forPath(entry.relativePath);
  if (maxBytes <= 0 || maxBytes > maxWorkspaceMediaPreviewBytes) {
    throw ArgumentError.value(maxBytes, 'maxBytes');
  }
  if (format == null ||
      entry.isDirectory ||
      entry.sizeBytes <= 0 ||
      entry.sizeBytes > maxBytes ||
      !isCurrent()) {
    throw StateError('Media preview unavailable.');
  }
  void ensureCurrent() {
    if (!isCurrent()) throw StateError('Media preview cancelled.');
  }

  final directory = await temporaryRoot.createTemp('alera-media-preview-');
  RandomAccessFile? output;
  var retained = false;
  try {
    ensureCurrent();
    final file = File(
      '${directory.path}${Platform.pathSeparator}preview.${format.extension}',
    );
    output = await file.open(mode: FileMode.write);
    var offset = 0;
    String? mime;
    // Read a minimum initial signature in the first page. Normal Host
    // responses return the requested range except at EOF.
    while (offset < entry.sizeBytes) {
      ensureCurrent();
      final length = math.min(
        maxMobileWorkspaceFileRangeBytes,
        entry.sizeBytes - offset,
      );
      final page = await read(entry.relativePath, offset, length);
      ensureCurrent();
      validateWorkspaceMediaRange(
        entry: entry,
        format: format,
        page: page,
        offset: offset,
        length: length,
        previousMime: mime,
      );
      mime = page.mimeType;
      await output.writeFrom(page.bytes);
      ensureCurrent();
      offset = page.nextOffset;
      onProgress?.call(offset, entry.sizeBytes);
    }
    await output.close();
    output = null;
    ensureCurrent();
    retained = true;
    return WorkspaceMediaPreview._(file, format);
  } finally {
    try {
      await output?.close();
    } finally {
      if (!retained) {
        await directory.delete(recursive: true);
      }
    }
  }
}
