import 'dart:io';

import 'package:alera/src/shared/infra/files/path_identity.dart';
import 'package:path/path.dart' as p;

/// One drop never opens more tabs than this.
const int maxDroppedFiles = 20;

/// A dropped file. [relativePath] is set when it belongs to the project.
typedef DroppedFile = ({String path, String? relativePath});

/// What a drop of files from the computer on the tabs or the editor opens.
class const DroppedFilesPlan({
  final List<DroppedFile> files = const <DroppedFile>[],
  final int folders = 0,
  final List<String> missing = const <String>[],
  final int overLimit = 0,
});

/// Sorts dropped [paths]. Links are followed first: one inside the project may
/// lead out of it, and the editor refuses a link that leaves its folder.
Future<DroppedFilesPlan> planDroppedFiles({
  required String workspacePath,
  required Iterable<String> paths,
}) async {
  final root = await _resolved(workspacePath);
  final files = <DroppedFile>[];
  final missing = <String>[];
  var folders = 0;
  var overLimit = 0;
  for (final dropped in paths) {
    if (!p.isAbsolute(dropped)) continue;
    final path = p.normalize(withoutWindowsPathPrefix(dropped));
    switch (await FileSystemEntity.type(path)) {
      case FileSystemEntityType.directory:
        folders += 1;
        continue;
      case FileSystemEntityType.notFound:
        missing.add(p.basename(path));
        continue;
      default:
    }
    final target = await _resolved(path);
    final inside = relativePathWithin(root: root, path: target);
    final file = inside != null
        ? (
            path: path,
            relativePath:
                (relativePathWithin(root: workspacePath, path: path) ?? inside)
                    .replaceAll(p.separator, '/'),
          )
        : (
            path: await FileSystemEntity.isLink(path) ? target : path,
            relativePath: null,
          );
    if (files.any((other) => isSamePath(other.path, file.path))) continue;
    if (files.length == maxDroppedFiles) {
      overLimit += 1;
      continue;
    }
    files.add(file);
  }
  return DroppedFilesPlan(
    files: files,
    folders: folders,
    missing: missing,
    overLimit: overLimit,
  );
}

Future<String> _resolved(String path) async {
  try {
    return withoutWindowsPathPrefix(await File(path).resolveSymbolicLinks());
  } on FileSystemException {
    return path;
  }
}
