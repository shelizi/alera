import 'dart:async';
import 'dart:collection';
import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_image_preview.dart';

const int maxAutomaticThumbnailBytes = 256 * 1024;
const int maxAutomaticThumbnailRequests = 32;
const int maxAutomaticThumbnailTransferBytes = 4 * 1024 * 1024;
const int maxThumbnailPixels = 16 * 1024 * 1024;

bool isWorkspaceRasterImage(String path) => const {
  'png', 'jpg', 'jpeg', 'gif', 'webp',
}.contains(path.split('.').last.toLowerCase()) && path.split('/').last.contains('.');

class MobileWorkspaceThumbnail {
  const MobileWorkspaceThumbnail({
    required this.bytes,
    required this.width,
    required this.height,
    required this.mimeType,
    this.media,
  });
  final Uint8List bytes;
  final int width;
  final int height;
  final String mimeType;
  final MobileWorkspaceMediaReceipt? media;
  bool get hasImage => bytes.isNotEmpty;
}

/// Decode only one bounded frame. Inspect dimensions before allocating the
/// decoded image, including for compressed images with very large dimensions.
Future<MobileWorkspaceThumbnail> decodeWorkspaceThumbnail(
  MobileWorkspaceImagePreview preview, {
  int maxEdge = 192,
}) async {
  if (maxEdge < 1 || maxEdge > 1024) throw ArgumentError.value(maxEdge);
  final buffer = await ui.ImmutableBuffer.fromUint8List(preview.bytes);
  ui.ImageDescriptor? descriptor;
  ui.Codec? codec;
  ui.Image? image;
  try {
    descriptor = await ui.ImageDescriptor.encoded(buffer);
    final width = descriptor.width;
    final height = descriptor.height;
    if (width <= 0 || height <= 0 || width > 8192 || height > 8192 ||
        width * height > maxThumbnailPixels) {
      throw const FormatException('Image dimensions exceed the preview limit.');
    }
    final scale = math.min(1.0, maxEdge / math.max(width, height));
    codec = await descriptor.instantiateCodec(
      targetWidth: math.max(1, (width * scale).round()),
      targetHeight: math.max(1, (height * scale).round()),
    );
    image = (await codec.getNextFrame()).image;
    final data = await image.toByteData(format: ui.ImageByteFormat.png);
    if (data == null || data.lengthInBytes > 4 * 1024 * 1024) {
      throw const FormatException('Image preview could not be encoded.');
    }
    return MobileWorkspaceThumbnail(
      bytes: data.buffer.asUint8List(data.offsetInBytes, data.lengthInBytes),
      width: width, height: height, mimeType: preview.mimeType,
    );
  } finally {
    image?.dispose();
    codec?.dispose();
    descriptor?.dispose();
    buffer.dispose();
  }
}

typedef WorkspaceHostImagePreview = Future<MobileWorkspaceImageReceipt> Function(MobileWorkspaceDirectoryEntry entry, int maxEdge);

typedef WorkspaceHostMediaPreview = Future<MobileWorkspaceMediaReceipt> Function(MobileWorkspaceDirectoryEntry entry, int maxEdge);

typedef WorkspaceThumbnailRead = Future<MobileWorkspaceFileRange> Function(
  String path, int offset, int length,
);

Future<MobileWorkspaceThumbnail> loadWorkspaceThumbnail(
  MobileWorkspaceDirectoryEntry entry,
  WorkspaceThumbnailRead read, {
  required bool Function() isCurrent,
  int maxBytes = maxAutomaticThumbnailBytes,
  int maxEdge = 192,
}) async {
  if (entry.isDirectory || !isWorkspaceRasterImage(entry.relativePath) ||
      entry.sizeBytes <= 0 || entry.sizeBytes > maxBytes || !isCurrent()) {
    throw StateError('Image preview is unavailable.');
  }
  final preview = await loadWorkspaceImagePreview((offset, length) async {
    if (!isCurrent()) throw StateError('Image preview cancelled.');
    final range = await read(entry.relativePath, offset, length);
    if (!isCurrent() || range.relativePath != entry.relativePath ||
        range.totalBytes != entry.sizeBytes) {
      throw const FormatException('Workspace image changed.');
    }
    return range;
  }, maxBytes: entry.sizeBytes);
  if (!isCurrent()) throw StateError('Image preview cancelled.');
  final result = await decodeWorkspaceThumbnail(preview, maxEdge: maxEdge);
  if (!isCurrent()) throw StateError('Image preview cancelled.');
  return result;
}

/// Host returns an already bounded, validated RGBA PNG. Verify the actual
/// decoder dimensions before presenting it and preserve the original size.
Future<MobileWorkspaceThumbnail> loadHostWorkspaceThumbnail(
  MobileWorkspaceDirectoryEntry entry,
  WorkspaceHostImagePreview preview, {
  required bool Function() isCurrent,
  int maxEdge = 192,
}) async {
  if (!isCurrent() || entry.isDirectory || !isWorkspaceRasterImage(entry.relativePath) ||
      entry.sizeBytes <= 0 || entry.sizeBytes > maxHostImagePreviewSourceBytes) {
    throw StateError('Host image preview unavailable.');
  }
  final result = await preview(entry, maxEdge);
  if (!isCurrent()) throw StateError('Host image preview cancelled.');
  // Re-encode a single frame locally too, so even a malformed or animated
  // response cannot trigger an unbounded image animation in the UI.
  final decoded = await decodeWorkspaceThumbnail(
    MobileWorkspaceImagePreview(relativePath: entry.relativePath,
        mimeType: 'image/png', bytes: result.bytes), maxEdge: maxEdge,
  );
  if (!isCurrent() || decoded.width != result.previewWidth ||
      decoded.height != result.previewHeight ||
      decoded.width > maxEdge || decoded.height > maxEdge) {
    throw const FormatException('Invalid or cancelled Host image preview.');
  }
  return MobileWorkspaceThumbnail(bytes: decoded.bytes,
      width: result.width, height: result.height, mimeType: result.mimeType);
}

/// Use a single bounded, locally decoded frame, or preserve metadata when
/// the Host cannot extract a frame. Never fetch the original media.
Future<MobileWorkspaceThumbnail> loadHostWorkspaceMediaThumbnail(
  MobileWorkspaceDirectoryEntry entry,
  WorkspaceHostMediaPreview preview, {
  required bool Function() isCurrent,
  int maxEdge = 192,
}) async {
  if (!isCurrent() || !canRequestWorkspaceMediaPreview(entry, maxEdge)) {
    throw StateError('Host media preview unavailable.');
  }
  final result = await preview(entry, maxEdge);
  if (!isCurrent() || result.mimeType != workspaceMediaPreviewMime(entry.relativePath)) {
    throw StateError('Host media preview changed.');
  }
  final frame = result.thumbnail;
  var bytes = Uint8List(0);
  if (frame != null) {
    if (maxEdge == 0 || frame.width > maxEdge || frame.height > maxEdge) {
      throw const FormatException('Unexpected media preview frame.');
    }
    final decoded = await decodeWorkspaceThumbnail(
      MobileWorkspaceImagePreview(relativePath: entry.relativePath,
          mimeType: 'image/png', bytes: frame.bytes), maxEdge: maxEdge,
    );
    if (decoded.width != frame.width || decoded.height != frame.height) {
      throw const FormatException('Media preview frame dimensions changed.');
    }
    bytes = decoded.bytes;
  }
  if (!isCurrent()) throw StateError('Host media preview cancelled.');
  return MobileWorkspaceThumbnail(bytes: bytes, width: result.width ?? 0,
      height: result.height ?? 0, mimeType: result.mimeType, media: result);
}

class _ThumbnailJob {
  _ThumbnailJob(this.entry, this.result);
  final MobileWorkspaceDirectoryEntry entry;
  final Completer<MobileWorkspaceThumbnail?> result;
}

/// One verified directory visit owns this loader. No disk cache, no automatic
/// original downloads for larger files, no retries, and at most two concurrent decoders.
/// Budget includes failed/queued requests to avoid repeated reads on scroll.
class MobileWorkspaceThumbnailLoader {
  MobileWorkspaceThumbnailLoader({
    required this.read,
    required this.isCurrent,
    this.hostPreview,
    this.hostMediaPreview,
    this.maxRequests = maxAutomaticThumbnailRequests,
    this.maxTransferBytes = maxAutomaticThumbnailTransferBytes,
  });

  final WorkspaceThumbnailRead read;
  final WorkspaceHostImagePreview? hostPreview;
  final WorkspaceHostMediaPreview? hostMediaPreview;
  final bool Function() isCurrent;
  final int maxRequests;
  final int maxTransferBytes;
  final _requests = <(String, int, int?), Future<MobileWorkspaceThumbnail?>>{};
  final _pending = Queue<_ThumbnailJob>();
  int _reserved = 0;
  int _active = 0;
  bool _disposed = false;

  bool get _current => !_disposed && isCurrent();

  Future<MobileWorkspaceThumbnail?>? cached(MobileWorkspaceDirectoryEntry entry) =>
      _current ? _requests[(entry.relativePath, entry.sizeBytes, entry.modifiedAtMs)] : null;

  Future<MobileWorkspaceThumbnail?>? request(MobileWorkspaceDirectoryEntry entry) {
    final media = hostMediaPreview != null && canRequestWorkspaceMediaPreview(entry, 192);
    final image = isWorkspaceRasterImage(entry.relativePath) &&
        entry.sizeBytes > 0 && entry.sizeBytes <= (hostPreview == null
            ? maxAutomaticThumbnailBytes : maxHostImagePreviewSourceBytes);
    if (!_current || entry.isDirectory || (!media && !image)) {
      return null;
    }
    final key = (entry.relativePath, entry.sizeBytes, entry.modifiedAtMs);
    final previous = _requests[key];
    if (previous != null) return previous;
    final reservation = media || hostPreview != null
        ? maxHostImageThumbnailBytes : entry.sizeBytes;
    if (_requests.length >= maxRequests || _reserved + reservation > maxTransferBytes) {
      return null;
    }
    _reserved += reservation;
    final result = Completer<MobileWorkspaceThumbnail?>();
    _requests[key] = result.future;
    _pending.add(_ThumbnailJob(entry, result));
    scheduleMicrotask(_pump);
    return result.future;
  }

  void _pump() {
    if (!_current) {
      while (_pending.isNotEmpty) {
        _pending.removeFirst().result.complete(null);
      }
      return;
    }
    while (_active < 2 && _pending.isNotEmpty) {
      final job = _pending.removeFirst();
      _active++;
      unawaited(_run(job));
    }
  }

  Future<void> _run(_ThumbnailJob job) async {
    MobileWorkspaceThumbnail? thumbnail;
    try {
      final remote = hostPreview;
      final media = hostMediaPreview;
      thumbnail = media != null && canRequestWorkspaceMediaPreview(job.entry, 192)
          ? await loadHostWorkspaceMediaThumbnail(job.entry, media, isCurrent: () => _current)
          : remote == null
          ? await loadWorkspaceThumbnail(job.entry, read, isCurrent: () => _current)
          : await loadHostWorkspaceThumbnail(job.entry, remote, isCurrent: () => _current);
    } on Object {
      // Invalid, changed or unsupported files retain their type icon.
    } finally {
      _active--;
      job.result.complete(_current ? thumbnail : null);
      _pump();
    }
  }

  void dispose() {
    _disposed = true;
    _requests.clear();
    _pump();
  }
}
