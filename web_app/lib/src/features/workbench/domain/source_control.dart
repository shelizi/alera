import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/domain/path_tree.dart';

/// What Source Control can do with the whole workspace.
enum SourceControlAction(final String label) {
  commit('Commit'),
  commitPush('Commit & Push'),
  commitSync('Commit & Sync'),
  stageAll('Stage All'),
  unstageAll('Unstage All'),
  discardAll('Discard All'),
  fetch('Fetch'),
  pull('Pull'),
  push('Push'),
  sync('Sync'),
  publish('Publish Branch'),
  stashes('Stashes'),
}

typedef ChangeRow = (MobileWorkspaceGitStatusEntry, MobileGitDiffArea);

/// What there is to do, which decides what the big button offers.
class const SourceControlState({
  required final List<ChangeRow> changes,
  required final MobileGitSyncState? sync,

  /// Whether the Host can commit and discard here.
  final bool canCommit = true,
  final bool canDiscard = true,
  final bool canStash = false,
}) {
  List<String> _paths(bool Function(MobileGitDiffArea area) wanted) => [
    for (final (item, area) in changes)
      if (wanted(area)) item.relativePath,
  ];

  List<String> get staged => _paths((area) => area == .staged);
  List<String> get stageable => _paths((area) => area != .staged);

  /// Discarding an untracked file would delete its only copy.
  List<String> get discardable => _paths((area) => area == .unstaged);

  int get ahead => sync?.ahead ?? 0;
  int get behind => sync?.behind ?? 0;

  bool allows(SourceControlAction action) {
    final sync = this.sync;
    final remote = sync != null && sync.remotes.isNotEmpty;
    final published = remote && sync.canSyncBranch && sync.upstream != null;
    return switch (action) {
      .commit => canCommit && staged.isNotEmpty,
      .commitPush =>
        canCommit && staged.isNotEmpty && remote && sync.canSyncBranch,
      .commitSync => canCommit && staged.isNotEmpty && published,
      .stageAll => stageable.isNotEmpty,
      .unstageAll => staged.isNotEmpty,
      .discardAll => canDiscard && discardable.isNotEmpty,
      .fetch => remote,
      // The Host only pulls into a clean working tree.
      .pull => published && sync.clean && behind > 0,
      .push => published && ahead > 0,
      .sync => published && (behind > 0 ? sync.clean : ahead > 0),
      .publish => remote && sync.canSyncBranch && sync.upstream == null,
      .stashes => canStash,
    };
  }

  /// The next step, in the desktop's order.
  SourceControlAction get primary => [
    SourceControlAction.commit,
    SourceControlAction.publish,
    if (ahead > 0 && behind > 0) SourceControlAction.sync,
    SourceControlAction.pull,
    SourceControlAction.push,
    SourceControlAction.stageAll,
    SourceControlAction.fetch,
  ].firstWhere(allows, orElse: () => .commit);
}

/// A line of the list of changes: a group, a folder or a file.
sealed class ChangeLine();

class ChangeGroupLine({
  /// Null for all changes in one group.
  required final MobileGitDiffArea? area,
  required final int count,
}) extends ChangeLine {
  String get key => 'group:${area?.name ?? 'all'}';
}

class ChangeFolderLine({
  required final MobileGitDiffArea? area,
  required final PathTreeRow<ChangeRow> row,
}) extends ChangeLine {
  String get key => 'folder:${area?.name ?? 'all'}:${row.path}';
}

class ChangeFileLine({
  required final ChangeRow change,

  /// Null in a flat list, which shows the folder beside the name.
  required final int? depth,
}) extends ChangeLine;

List<ChangeLine> changeLines(
  List<ChangeRow> changes, {
  required bool byArea,
  required bool asTree,
  required Set<String> collapsed,
  String filter = '',
}) {
  final needle = filter.trim().toLowerCase();
  final found = [
    for (final change in changes)
      if (change.$1.relativePath.toLowerCase().contains(needle)) change,
  ];
  final lines = <ChangeLine>[];
  void group(MobileGitDiffArea? area, List<ChangeRow> items) {
    if (items.isEmpty) return;
    final header = ChangeGroupLine(area: area, count: items.length);
    lines.add(header);
    if (collapsed.contains(header.key)) return;
    if (!asTree) {
      lines.addAll([
        for (final item in items) ChangeFileLine(change: item, depth: null),
      ]);
      return;
    }
    int? hiddenBelow;
    for (final row in pathTree([
      for (final item in items) (item.$1.relativePath, item),
    ], compact: true)) {
      if (hiddenBelow != null && row.depth > hiddenBelow) continue;
      hiddenBelow = null;
      if (row.value case final change?) {
        lines.add(ChangeFileLine(change: change, depth: row.depth));
        continue;
      }
      final folder = ChangeFolderLine(area: area, row: row);
      lines.add(folder);
      if (collapsed.contains(folder.key)) hiddenBelow = row.depth;
    }
  }

  if (byArea) {
    for (final area in const <MobileGitDiffArea>[
      .staged,
      .unstaged,
      .untracked,
    ]) {
      group(area, [
        for (final change in found)
          if (change.$2 == area) change,
      ]);
    }
  } else {
    group(null, found);
  }
  return lines;
}
