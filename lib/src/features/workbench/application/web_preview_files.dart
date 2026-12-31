import 'dart:io';

import 'package:alera/src/features/workbench/domain/web_preview_target.dart';
import 'package:alera/src/shared/infra/files/path_identity.dart';
import 'package:path/path.dart' as p;

/// Which files of a workspace the page of one HTML file may read. The page is
/// not trusted, so the rules are the ones of `web_preview_file` in
/// `rust/alera-core/src/web_preview.rs`.
class WebPreviewFiles({required final String workspacePath}) {
  /// The full path of [requested], which is relative to the workspace and
  /// already decoded, or null when the page of [entry] may not have it.
  ///
  /// The page gets what is in its own folder and below. From the rest of the
  /// workspace it gets only what pages are made of, such as styles and
  /// pictures. [entry] itself has to be an HTML file also behind a link,
  /// because the system would start anything else as a program.
  ///
  /// Links are followed before the check, so none can lead out of the
  /// workspace. Hidden files, such as `.env` and `.git`, are refused unless the
  /// previewed file is in that hidden folder itself: a page could send them
  /// elsewhere.
  Future<String?> resolve({
    required String entry,
    required String requested,
  }) async {
    final folder = webPreviewPathParts(entry);
    final parts = webPreviewPathParts(requested);
    if (folder == null || parts == null) return null;
    final isEntry = folder.join('/') == parts.join('/');
    folder.removeLast();
    if (_showsHidden(folder, parts)) return null;
    try {
      final root = await Directory(workspacePath).resolveSymbolicLinks();
      final file = await File(p.joinAll([root, ...parts]))
          .resolveSymbolicLinks();
      final inside = relativePathWithin(root: root, path: file);
      if (inside == null ||
          _showsHidden(folder, p.split(inside)) ||
          !await FileSystemEntity.isFile(file)) {
        return null;
      }
      if (isEntry) return isWebPreviewFilePath(file) ? file : null;
      if (_isPagePart(file)) return file;
      final own = await Directory(p.joinAll([root, ...folder]))
          .resolveSymbolicLinks();
      return isPathWithinOrSame(own, file) ? file : null;
    } on FileSystemException {
      return null;
    }
  }

  /// Styles, scripts, pictures, fonts, sound and video.
  static bool _isPagePart(String path) {
    final type = webPreviewMimeType(path);
    return const {'text/css', 'text/javascript'}.contains(type) ||
        const {
          'image',
          'font',
          'audio',
          'video',
        }.contains(type.split('/').first);
  }

  static bool _showsHidden(List<String> folder, List<String> path) {
    var shared = 0;
    while (shared < folder.length &&
        shared < path.length &&
        folder[shared] == path[shared]) {
      shared++;
    }
    return path.skip(shared).any((part) => part.startsWith('.'));
  }
}

/// What the browser has to know to run scripts and draw pictures. It is left to
/// guess the encoding of text, which the file can name itself.
String webPreviewMimeType(String path) =>
    switch (p.extension(path).toLowerCase()) {
      '.html' || '.htm' => 'text/html',
      '.xhtml' => 'application/xhtml+xml',
      '.css' => 'text/css',
      '.js' || '.mjs' || '.cjs' => 'text/javascript',
      '.json' || '.map' => 'application/json',
      '.webmanifest' => 'application/manifest+json',
      '.wasm' => 'application/wasm',
      '.xml' => 'application/xml',
      '.txt' || '.md' || '.csv' => 'text/plain',
      '.svg' => 'image/svg+xml',
      '.png' => 'image/png',
      '.jpg' || '.jpeg' => 'image/jpeg',
      '.gif' => 'image/gif',
      '.webp' => 'image/webp',
      '.avif' => 'image/avif',
      '.bmp' => 'image/bmp',
      '.ico' => 'image/x-icon',
      '.woff' => 'font/woff',
      '.woff2' => 'font/woff2',
      '.ttf' => 'font/ttf',
      '.otf' => 'font/otf',
      '.mp3' => 'audio/mpeg',
      '.m4a' => 'audio/mp4',
      '.wav' => 'audio/wav',
      '.ogg' => 'audio/ogg',
      '.mp4' => 'video/mp4',
      '.webm' => 'video/webm',
      '.pdf' => 'application/pdf',
      _ => 'application/octet-stream',
    };
