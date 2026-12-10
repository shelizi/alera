import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/infra/local_workspace_directory_places_repository.dart';

const mobileWorkspaceEntryDetailsCapability = 'mobileWorkspaceEntryDetailsV1';
const maxWorkspaceFolderDetailsEntries = 10000;
const maxWorkspaceDetailsBytes = 9007199254740991;

bool canInspectWorkspaceEntryDetails(MobileWorkspaceDirectoryEntry entry) =>
    entry.relativePath.isNotEmpty &&
    entry.relativePath.split('/').last == entry.name &&
    !entry.relativePath.contains('\uFFFD') &&
    validWorkspaceDirectoryPlace(entry.relativePath);

class WorkspaceFolderContents {
  const WorkspaceFolderContents._(
    this.files,
    this.folders,
    this.totalBytes,
    this.excludedEntries,
    this.scannedEntries,
    this.limit,
  );
  final int files;
  final int folders;
  final int totalBytes;
  final int excludedEntries;
  final int scannedEntries;
  final String? limit;
  bool get complete => limit == null;

  factory WorkspaceFolderContents.parse(Object? raw) {
    if (raw is! Map) throw const FormatException('Invalid folder contents');
    int bounded(String field, int max) {
      final value = raw[field];
      if (value is! int || value < 0 || value > max) {
        throw const FormatException('Folder contents exceeds bounds');
      }
      return value;
    }

    final files = bounded('files', maxWorkspaceFolderDetailsEntries);
    final folders = bounded('folders', maxWorkspaceFolderDetailsEntries);
    final bytes = bounded('totalBytes', maxWorkspaceDetailsBytes);
    final excluded = bounded(
      'excludedEntries',
      maxWorkspaceFolderDetailsEntries,
    );
    final scanned = bounded('scannedEntries', maxWorkspaceFolderDetailsEntries);
    final limit = raw['limit'];
    final counted = files + folders + excluded;
    if (counted > scanned ||
        scanned - counted > 1 ||
        (limit == null && counted != scanned) ||
        (limit != null &&
            !const {
              'entryLimit',
              'depthLimit',
              'timeLimit',
              'sizeLimit',
            }.contains(limit)) ||
        (limit == 'entryLimit' &&
            (scanned != maxWorkspaceFolderDetailsEntries ||
                counted != scanned)) ||
        (files == 0 && bytes != 0)) {
      throw const FormatException('Inconsistent folder contents');
    }
    return WorkspaceFolderContents._(
      files,
      folders,
      bytes,
      excluded,
      scanned,
      limit as String?,
    );
  }
}

bool _validAbsolutePath(String path, String relative, String style) {
  if (path.isEmpty ||
      utf8.encode(path).length > 32768 ||
      path.contains('\uFFFD') ||
      path.runes.any((rune) => rune < 32 || (rune >= 127 && rune <= 159))) {
    return false;
  }
  if (style == 'posix') {
    return path.startsWith('/') &&
        path.endsWith('/$relative') &&
        !path.split('/').any((part) => part == '.' || part == '..');
  }
  if (style == 'windows') {
    if (path.contains('/') ||
        path.startsWith(r'\\.\') ||
        path.split(r'\').any((part) => part == '.' || part == '..') ||
        !(RegExp(r'^[A-Za-z]:\\').hasMatch(path) ||
            (path.startsWith(r'\\') &&
                path
                        .substring(2)
                        .split(r'\')
                        .where((part) => part.isNotEmpty)
                        .length >=
                    3))) {
      return false;
    }
    return path.endsWith('\\${relative.replaceAll('/', r'\')}');
  }
  return false;
}

class WorkspaceEntryDetails {
  const WorkspaceEntryDetails._({
    required this.relativePath,
    required this.absolutePath,
    required this.pathStyle,
    required this.isDirectory,
    required this.includeHidden,
    required this.fileSizeBytes,
    required this.modifiedAtMs,
    required this.contents,
  });
  final String relativePath;
  final String absolutePath;
  final String pathStyle;
  final bool isDirectory;
  final bool includeHidden;
  final int? fileSizeBytes;
  final int? modifiedAtMs;
  final WorkspaceFolderContents? contents;

  factory WorkspaceEntryDetails.parse(
    Object? raw,
    MobileWorkspaceDirectoryEntry entry, {
    required bool includeHidden,
    required bool calculateContents,
  }) {
    if (!canInspectWorkspaceEntryDetails(entry) ||
        raw is! Map ||
        raw['relativePath'] != entry.relativePath ||
        raw['isDirectory'] != entry.isDirectory ||
        raw['includeHidden'] != includeHidden ||
        raw['absolutePath'] is! String ||
        raw['pathStyle'] is! String ||
        (calculateContents && !entry.isDirectory)) {
      throw const FormatException('Entry details scope differs');
    }
    final path = raw['absolutePath'] as String;
    final style = raw['pathStyle'] as String;
    final fileSize = raw['fileSizeBytes'];
    final modified = raw['modifiedAtMs'];
    if (!_validAbsolutePath(path, entry.relativePath, style) ||
        (entry.isDirectory
            ? fileSize != null
            : fileSize is! int ||
                  fileSize < 0 ||
                  fileSize > maxWorkspaceDetailsBytes) ||
        (modified != null &&
            (modified is! int ||
                modified < 0 ||
                modified > 8640000000000000)) ||
        (calculateContents
            ? raw['contents'] == null
            : raw['contents'] != null)) {
      throw const FormatException('Invalid entry metadata');
    }
    return WorkspaceEntryDetails._(
      relativePath: entry.relativePath,
      absolutePath: path,
      pathStyle: style,
      isDirectory: entry.isDirectory,
      includeHidden: includeHidden,
      fileSizeBytes: fileSize as int?,
      modifiedAtMs: modified as int?,
      contents: calculateContents
          ? WorkspaceFolderContents.parse(raw['contents'])
          : null,
    );
  }
}
