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
    final raw = value['entries'] as List;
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
