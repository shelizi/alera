import 'package:alera/src/features/workbench/application/workspace_explorer_projection_index.dart';
import 'package:flutter_directory_tree/flutter_directory_tree.dart' as tree;

/// Preserve the previous expansion and selection semantics, but flatten
/// once for the complete expansion set rather than once for every folder.
/// The noncanonical index retains binding iteration order for aliases.
void restoreWorkspaceExplorerControllerState({
  required tree.DirectoryTreeController controller,
  required WorkspaceExplorerProjectionIndex index,
  required Set<String> expandedPaths,
  required String? selectedPath,
}) {
  controller.expansions.expandAll(index.boundNodeIdsForPaths(expandedPaths));
  if (selectedPath != null) {
    final selectedId = index.boundNodeIdsForPaths({selectedPath}).lastOrNull;
    if (selectedId != null) controller.selection.selectOnly(selectedId);
  }
}

/// Keep the first visible row as the selection anchor and preserve the
/// original toggle semantics, while avoiding one notification per row.
/// [uniqueIds] is only valid for rows from a verified unique-ID snapshot
/// (including a filtered subsequence of that snapshot).
/// Returns the first selected row ID, or null for an empty input.
String? selectAllWorkspaceExplorerNodes(
  tree.DirectoryTreeController controller,
  Iterable<tree.VisibleNode> nodes, {
  bool uniqueIds = false,
}) {
  final first = nodes.firstOrNull;
  if (first == null) return null;
  final selection = controller.selection;
  selection.performBatch(() {
    selection.selectOnly(first.id);
    if (uniqueIds && selection.mode == tree.SelectionMode.multi) {
      selection.addAll(nodes.skip(1).map((node) => node.id));
    } else {
      // Preserve duplicate-toggle and single-selection behavior for callers
      // that cannot prove the unique-ID invariant.
      for (final node in nodes.skip(1)) {
        selection.toggle(node.id);
      }
    }
  });
  return first.id;
}
