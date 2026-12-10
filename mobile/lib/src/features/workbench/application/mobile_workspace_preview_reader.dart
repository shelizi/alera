import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_image_preview.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';

/// Reuse the exact first range fetched to detect an image. The range belongs
/// only to this read attempt; reloads and new connections use a fresh reader.
/// The image loader still checks all offsets, sizes, MIME and image signatures.
class MobileWorkspacePreviewReader {
  MobileWorkspacePreviewReader(this._read, {required this.isCancelled});

  final Future<MobileWorkspaceFileRange> Function(int, int) _read;
  final bool Function() isCancelled;
  MobileWorkspaceFileRange? _firstImageRange;

  Future<MobileWorkspaceFileRange> _checkedRead(int offset, int length) async {
    if (isCancelled()) throw StateError('File preview cancelled.');
    final range = await _read(offset, length);
    if (isCancelled()) throw StateError('File preview cancelled.');
    return range;
  }

  Future<MobileWorkspaceTextPreview> readText() async {
    _firstImageRange = null;
    final preview = await loadWorkspaceTextPreview((offset, length) async {
      final range = await _checkedRead(offset, length);
      if (offset == 0 &&
          !range.isText &&
          isSupportedMobileWorkspaceImageMime(range.mimeType) &&
          range.totalBytes <= maxMobileWorkspaceImagePreviewBytes &&
          range.totalBytes > 0) {
        _firstImageRange = range;
      }
      return range;
    });
    return preview;
  }

  Future<MobileWorkspaceImagePreview> readImage() async {
    final prefix = _firstImageRange;
    _firstImageRange = null;
    return loadWorkspaceImagePreview((offset, length) async {
      if (isCancelled()) throw StateError('File preview cancelled.');
      if (offset == 0 && prefix != null && prefix.bytes.length <= length) {
        return prefix;
      }
      return _checkedRead(offset, length);
    });
  }
}
