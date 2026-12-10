import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/infra/local_workspace_directory_places_repository.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename.dart';

const mobileWorkspaceZipCapability = 'mobileWorkspaceZipV1';
const maxWorkspaceZipSourceBytes = 256 * 1024 * 1024;
const maxWorkspaceZipExpandedBytes = 256 * 1024 * 1024;
const maxWorkspaceZipInventoryEntries = 1024;

bool canInspectWorkspaceZip(MobileWorkspaceDirectoryEntry entry) =>
    !entry.isDirectory &&
    entry.name.toLowerCase().endsWith('.zip') &&
    entry.sizeBytes >= 22 &&
    entry.sizeBytes <= maxWorkspaceZipSourceBytes &&
    entry.relativePath.split('/').last == entry.name &&
    validWorkspaceDirectoryPlace(entry.relativePath);

bool workspaceZipDigest(Object? value) =>
    value is String && RegExp(r'^[a-f0-9]{64}$').hasMatch(value);

class const WorkspaceZipInventoryEntry({
  required final String relativePath,
  required final bool isDirectory,
  required final int sizeBytes,
});

class WorkspaceZipInventory {
  WorkspaceZipInventory._({
    required this.relativePath,
    required this.sizeBytes,
    required this.sha256,
    required this.expandedBytes,
    required List<WorkspaceZipInventoryEntry> entries,
  }) : entries = List.unmodifiable(entries);

  final String relativePath;
  final int sizeBytes;
  final String sha256;
  final int expandedBytes;
  final List<WorkspaceZipInventoryEntry> entries;
  int get folderCount => entries.where((item) => item.isDirectory).length;
  int get fileCount => entries.length - folderCount;

  factory WorkspaceZipInventory.parse(
    Object? value,
    MobileWorkspaceDirectoryEntry source,
  ) {
    if (!canInspectWorkspaceZip(source) ||
        value is! Map ||
        value['relativePath'] != source.relativePath ||
        value['sizeBytes'] != source.sizeBytes ||
        !workspaceZipDigest(value['sha256']) ||
        value['expandedBytes'] is! int ||
        value['entries'] is! List) {
      throw const FormatException('Invalid ZIP inventory scope');
    }
    final expanded = value['expandedBytes'] as int;
    final entries = _parseWorkspaceZipEntries(value['entries'], expanded);
    return WorkspaceZipInventory._(
      relativePath: source.relativePath,
      sizeBytes: source.sizeBytes,
      sha256: value['sha256'] as String,
      expandedBytes: expanded,
      entries: entries,
    );
  }
}

String? workspaceZipDestination(
  String directory,
  String name,
  WorkspaceZipInventory inventory,
) {
  if (!validWorkspaceDirectoryPlace(directory) ||
      !isSafeMobileWorkspaceFileName(name) ||
      utf8.encode(name).length > 255) {
    return null;
  }
  final path = directory.isEmpty ? name : '$directory/$name';
  if (!validWorkspaceDirectoryPlace(path) ||
      inventory.entries.any(
        (entry) => utf8.encode('$path/${entry.relativePath}').length > 4096,
      )) {
    return null;
  }
  return path;
}

class WorkspaceZipDestinationReview {
  const WorkspaceZipDestinationReview._(
    this.workspaceId,
    this.inventory,
    this.directory,
    this.name,
    this.destination,
    this.token,
  );
  final String workspaceId;
  final WorkspaceZipInventory inventory;
  final String directory;
  final String name;
  final String destination;
  final String token;

  factory WorkspaceZipDestinationReview.parse(
    Map<String, Object?> value,
    String workspaceId,
    WorkspaceZipInventory inventory,
    String directory,
    String name,
  ) {
    final destination = workspaceZipDestination(directory, name, inventory);
    if (destination == null ||
        value['workspaceId'] != workspaceId ||
        value['relativePath'] != inventory.relativePath ||
        value['sizeBytes'] != inventory.sizeBytes ||
        value['sourceSha256'] != inventory.sha256 ||
        value['destination'] != destination ||
        value['entryCount'] != inventory.entries.length ||
        value['expandedBytes'] != inventory.expandedBytes ||
        !workspaceZipDigest(value['token'])) {
      throw const FormatException('ZIP destination review differs');
    }
    return WorkspaceZipDestinationReview._(
      workspaceId,
      inventory,
      directory,
      name,
      destination,
      value['token'] as String,
    );
  }

  String verifyExtraction(Map<String, Object?> value) {
    final actual = WorkspaceZipDestinationReview.parse(
      value,
      workspaceId,
      inventory,
      directory,
      name,
    );
    if (actual.token != token || value['extracted'] != true) {
      throw const FormatException('ZIP extraction unconfirmed');
    }
    return destination;
  }
}

List<WorkspaceZipInventoryEntry> _parseWorkspaceZipEntries(
  Object? raw,
  Object? expanded,
) {
  if (expanded is! int || raw is! List) {
    throw const FormatException('Invalid ZIP inventory');
  }
  if (expanded < 0 ||
      expanded > maxWorkspaceZipExpandedBytes ||
      raw.length > maxWorkspaceZipInventoryEntries) {
    throw const FormatException('ZIP inventory exceeds limits');
  }
  final entries = <WorkspaceZipInventoryEntry>[];
  final paths = <String, WorkspaceZipInventoryEntry>{};
  var total = 0;
  var pathBytes = 0;
  for (final item in raw) {
    if (item is! Map ||
        item['relativePath'] is! String ||
        item['isDirectory'] is! bool ||
        item['sizeBytes'] is! int) {
      throw const FormatException('Invalid ZIP entry');
    }
    final path = item['relativePath'] as String;
    final directory = item['isDirectory'] as bool;
    final size = item['sizeBytes'] as int;
    if (path.isEmpty ||
        path.contains('\uFFFD') ||
        !validWorkspaceDirectoryPlace(path) ||
        path.split('/').length > 24 ||
        size < 0 ||
        size > maxWorkspaceZipExpandedBytes ||
        (directory && size != 0) ||
        paths.containsKey(path.toLowerCase())) {
      throw const FormatException('Unsafe ZIP inventory entry');
    }
    total += size;
    pathBytes += utf8.encode(path).length;
    if (total > maxWorkspaceZipExpandedBytes || pathBytes > 64 * 1024) {
      throw const FormatException('ZIP inventory exceeds bounds');
    }
    final entry = WorkspaceZipInventoryEntry(
      relativePath: path,
      isDirectory: directory,
      sizeBytes: size,
    );
    entries.add(entry);
    paths[path.toLowerCase()] = entry;
  }
  for (final entry in entries) {
    final index = entry.relativePath.lastIndexOf('/');
    if (index < 0) continue;
    final parent = entry.relativePath.substring(0, index);
    final found = paths[parent.toLowerCase()];
    if (found == null || !found.isDirectory || found.relativePath != parent) {
      throw const FormatException('ZIP inventory parent mismatch');
    }
  }
  if (total != expanded) {
    throw const FormatException('ZIP inventory size mismatch');
  }
  return List.unmodifiable(entries);
}

const mobileWorkspaceZipCreateCapability = 'mobileWorkspaceZipCreateV1';
const maxWorkspaceZipCreateRoots = 50;

bool canCreateWorkspaceZipSelection(
  String directory,
  List<MobileWorkspaceDirectoryEntry> roots,
  bool showHidden,
) {
  if (!validWorkspaceDirectoryPlace(directory) ||
      roots.isEmpty ||
      roots.length > maxWorkspaceZipCreateRoots) {
    return false;
  }
  final names = <String>{};
  var total = 0;
  for (final entry in roots) {
    if (!isSafeMobileWorkspaceFileName(entry.name) ||
        utf8.encode(entry.name).length > 255 ||
        !validWorkspaceDirectoryPlace(entry.relativePath) ||
        entry.relativePath !=
            (directory.isEmpty ? entry.name : '$directory/${entry.name}') ||
        (!showHidden && entry.name.startsWith('.')) ||
        !names.add(entry.name.toLowerCase()) ||
        entry.sizeBytes < 0 ||
        (entry.isDirectory && entry.sizeBytes != 0)) {
      return false;
    }
    total += entry.sizeBytes;
    if (total > maxWorkspaceZipExpandedBytes) return false;
  }
  return true;
}

class WorkspaceZipCreateSelection {
  WorkspaceZipCreateSelection({
    required this.directory,
    required List<MobileWorkspaceDirectoryEntry> roots,
    required this.showHidden,
  }) : roots = List.unmodifiable(roots) {
    if (!canCreateWorkspaceZipSelection(directory, this.roots, showHidden)) {
      throw ArgumentError('Invalid ZIP selection');
    }
  }
  final String directory;
  final List<MobileWorkspaceDirectoryEntry> roots;
  final bool showHidden;

  String get suggestedName {
    final name = roots.length == 1
        ? '${roots.single.name}.zip'
        : 'workspace-selection.zip';
    return isSafeMobileWorkspaceFileName(name) &&
            utf8.encode(name).length <= 255
        ? name
        : 'workspace-selection.zip';
  }

  List<Map<String, Object?>> get requestRoots => [
    for (final entry in roots)
      {
        'name': entry.name,
        'isDirectory': entry.isDirectory,
        'sizeBytes': entry.sizeBytes,
      },
  ];

  String? destination(String directory, String name) {
    if (!validWorkspaceDirectoryPlace(directory) ||
        !isSafeMobileWorkspaceFileName(name) ||
        !name.toLowerCase().endsWith('.zip') ||
        utf8.encode(name).length > 255) {
      return null;
    }
    final path = directory.isEmpty ? name : '$directory/$name';
    final folded = path.toLowerCase();
    if (!validWorkspaceDirectoryPlace(path) ||
        roots.any((root) {
          final source = root.relativePath.toLowerCase();
          return folded == source || folded.startsWith('$source/');
        })) {
      return null;
    }
    return path;
  }
}

class WorkspaceZipCreateReceipt {
  const WorkspaceZipCreateReceipt({
    required this.destination,
    required this.sizeBytes,
    required this.sha256,
  });
  final String destination;
  final int sizeBytes;
  final String sha256;
}

class WorkspaceZipCreateReview {
  const WorkspaceZipCreateReview._(
    this.workspaceId,
    this.selection,
    this.directory,
    this.name,
    this.destination,
    this.entries,
    this.expandedBytes,
    this.token,
  );
  final String workspaceId;
  final WorkspaceZipCreateSelection selection;
  final String directory;
  final String name;
  final String destination;
  final List<WorkspaceZipInventoryEntry> entries;
  final int expandedBytes;
  final String token;
  int get folderCount => entries.where((entry) => entry.isDirectory).length;
  int get fileCount => entries.length - folderCount;

  static void _verifyScope(
    Map<String, Object?> raw,
    String workspaceId,
    WorkspaceZipCreateSelection selection,
    String destination,
  ) {
    final roots = raw['roots'];
    final expected = selection.requestRoots;
    if (raw['workspaceId'] != workspaceId ||
        raw['sourceDirectory'] != selection.directory ||
        raw['showHidden'] != selection.showHidden ||
        raw['destination'] != destination ||
        roots is! List ||
        roots.length != expected.length ||
        !workspaceZipDigest(raw['token'])) {
      throw const FormatException('ZIP creation scope differs');
    }
    for (var i = 0; i < expected.length; i++) {
      final row = roots[i];
      if (row is! Map ||
          row.length != 3 ||
          expected[i].entries.any((item) => row[item.key] != item.value)) {
        throw const FormatException('ZIP selected roots differ');
      }
    }
  }

  factory WorkspaceZipCreateReview.parse(
    Map<String, Object?> raw,
    String workspaceId,
    WorkspaceZipCreateSelection selection,
    String directory,
    String name,
  ) {
    final destination = selection.destination(directory, name);
    if (destination == null) {
      throw const FormatException('Invalid ZIP creation destination');
    }
    _verifyScope(raw, workspaceId, selection, destination);
    final entries = _parseWorkspaceZipEntries(
      raw['entries'],
      raw['expandedBytes'],
    );
    if (raw['entryCount'] != entries.length) {
      throw const FormatException('ZIP entry count differs');
    }
    final roots = {for (final root in selection.roots) root.name: root};
    final seen = <String>{};
    for (final item in entries) {
      final parts = item.relativePath.split('/');
      final root = roots[parts.first];
      if (root == null ||
          (!root.isDirectory && parts.length != 1) ||
          (!selection.showHidden &&
              parts.any((part) => part.startsWith('.')))) {
        throw const FormatException('ZIP inventory leaves selected roots');
      }
      if (parts.length == 1) {
        if (root.isDirectory != item.isDirectory ||
            root.sizeBytes != item.sizeBytes) {
          throw const FormatException('ZIP root differs');
        }
        seen.add(root.name);
      }
    }
    if (seen.length != roots.length) {
      throw const FormatException('ZIP inventory omits selected roots');
    }
    return WorkspaceZipCreateReview._(
      workspaceId,
      selection,
      directory,
      name,
      destination,
      entries,
      raw['expandedBytes'] as int,
      raw['token'] as String,
    );
  }
  WorkspaceZipCreateReceipt verifyCreation(Map<String, Object?> raw) {
    _verifyScope(raw, workspaceId, selection, destination);
    final size = raw['sizeBytes'];
    if (raw['created'] != true ||
        raw['token'] != token ||
        raw['entryCount'] != entries.length ||
        raw['expandedBytes'] != expandedBytes ||
        size is! int ||
        size < 22 ||
        size > maxWorkspaceZipSourceBytes ||
        !workspaceZipDigest(raw['sha256'])) {
      throw const FormatException('ZIP creation is unconfirmed');
    }
    return WorkspaceZipCreateReceipt(
      destination: destination,
      sizeBytes: size,
      sha256: raw['sha256'] as String,
    );
  }
}
