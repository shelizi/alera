import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename.dart';

enum WorkspaceRenameMode { affixes, numbering, replace }

class WorkspaceRenameItem {
  const WorkspaceRenameItem(
    this.entry,
    this.name,
    this.destination,
    this.problem,
  );
  final MobileWorkspaceDirectoryEntry entry;
  final String name;
  final String destination;
  final String? problem;

  bool get changed => name != entry.name;
}

/// The preview never reserves an existing name, even when that source is
/// itself selected for renaming. This avoids swaps and cyclic rename plans.
List<WorkspaceRenameItem> planWorkspaceRenames({
  required List<MobileWorkspaceDirectoryEntry> entries,
  required String directory,
  required Set<String> existing,
  required WorkspaceRenameMode mode,
  required bool keepExtension,
  required String prefix,
  required String suffix,
  required String find,
  required String replacement,
  required bool ignoreCase,
  required int? start,
  required int? digits,
  required String separator,
}) {
  final occupied = existing.map((path) => path.toLowerCase()).toSet();
  final proposed = <(MobileWorkspaceDirectoryEntry, String, String, String?)>[];
  final counts = <String, int>{};
  for (var i = 0; i < entries.length; i++) {
    final entry = entries[i];
    final dot = keepExtension && !entry.isDirectory
        ? entry.name.lastIndexOf('.')
        : -1;
    final stem = dot > 0 ? entry.name.substring(0, dot) : entry.name;
    final extension = dot > 0 ? entry.name.substring(dot) : '';
    String? error;
    var transformed = stem;
    switch (mode) {
      case WorkspaceRenameMode.affixes:
        transformed = '$prefix$stem$suffix';
      case WorkspaceRenameMode.numbering:
        if (start == null ||
            digits == null ||
            start < 0 ||
            start + entries.length - 1 > 999999 ||
            digits < 1 ||
            digits > 6) {
          error = 'Start: 0–999999; digits: 1–6.';
        } else {
          transformed =
              '${(start + i).toString().padLeft(digits, '0')}$separator$stem';
        }
      case WorkspaceRenameMode.replace:
        if (find.isEmpty) {
          error = 'Enter text to find.';
        } else {
          // Literal replacement; dollar signs and regex metacharacters are
          // ordinary text, not capture substitutions.
          final pattern = RegExp(
            RegExp.escape(find),
            caseSensitive: !ignoreCase,
          );
          transformed = stem.replaceAllMapped(pattern, (_) => replacement);
        }
    }
    final name = '$transformed$extension';
    final path = directory.isEmpty ? name : '$directory/$name';
    final folded = path.toLowerCase();
    if (error == null &&
        (!isSafeMobileWorkspaceFileName(name) ||
            utf8.encode(name).length > 255 ||
            utf8.encode(path).length > 4096)) {
      error = 'Invalid or too long filename.';
    }
    if (error == null && name != entry.name) {
      if (folded == entry.relativePath.toLowerCase()) {
        error = 'Case-only rename is not supported.';
      } else if (occupied.contains(folded)) {
        error = 'Name already exists.';
      }
    }
    counts[folded] = (counts[folded] ?? 0) + 1;
    proposed.add((entry, name, path, error));
  }
  return [
    for (final (entry, name, path, problem) in proposed)
      WorkspaceRenameItem(
        entry,
        name,
        path,
        problem ??
            ((counts[path.toLowerCase()] ?? 0) > 1
                ? 'Duplicate destination.'
                : null),
      ),
  ];
}
