import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename.dart';

const maxWorkspaceDirectoryBatch = 50;

/// The items picked in one directory browser. It remembers paths, not entries,
/// so an item that left the list can never take part in an action.
class WorkspaceDirectorySelection {
  final Set<String> _paths = {};
  bool _active = false;

  bool get active => _active;
  int get count => _paths.length;

  bool contains(MobileWorkspaceDirectoryEntry entry) =>
      _paths.contains(entry.relativePath);

  List<MobileWorkspaceDirectoryEntry> entriesOf(
    List<MobileWorkspaceDirectoryEntry> items,
  ) => [
    for (final entry in items)
      if (contains(entry)) entry,
  ];

  /// True while exactly [entries] are still picked.
  bool holds(List<MobileWorkspaceDirectoryEntry> entries) =>
      _active && _paths.length == entries.length && entries.every(contains);

  void begin([MobileWorkspaceDirectoryEntry? entry]) {
    _active = true;
    _paths.clear();
    if (entry != null) _paths.add(entry.relativePath);
  }

  void clear() {
    _active = false;
    _paths.clear();
  }

  /// False when the batch is full, so nothing was changed.
  bool toggle(MobileWorkspaceDirectoryEntry entry) {
    if (_paths.remove(entry.relativePath)) return true;
    if (_paths.length >= maxWorkspaceDirectoryBatch) return false;
    _paths.add(entry.relativePath);
    return true;
  }

  /// Picks the loaded [items] up to the limit, or none when all were picked.
  /// Returns true when the limit left some of them out.
  bool toggleAll(List<MobileWorkspaceDirectoryEntry> items) {
    final maximum = items.length < maxWorkspaceDirectoryBatch
        ? items.length
        : maxWorkspaceDirectoryBatch;
    if (_paths.length == maximum) {
      _paths.clear();
    } else {
      for (final entry in items) {
        if (_paths.length >= maxWorkspaceDirectoryBatch) break;
        _paths.add(entry.relativePath);
      }
    }
    return items.length > maxWorkspaceDirectoryBatch &&
        _paths.length == maxWorkspaceDirectoryBatch;
  }
}

/// A batch acts on items of one folder. The filename search also lists items
/// of other folders, which may be picked but not changed together.
bool isDirectWorkspaceSelection(
  String directory,
  List<MobileWorkspaceDirectoryEntry> entries,
) {
  final prefix = directory.isEmpty ? '' : '$directory/';
  return entries.every(
        (entry) =>
            isSafeMobileWorkspaceFileName(entry.name) &&
            entry.relativePath == '$prefix${entry.name}',
      ) &&
      entries.map((entry) => entry.relativePath.toLowerCase()).toSet().length ==
          entries.length;
}
