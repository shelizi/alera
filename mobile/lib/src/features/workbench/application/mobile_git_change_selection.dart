import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';

/// Batch staging is intentionally limited to a single change area.
/// A file with both index and worktree edits can appear in both groups.
bool isSelectableGitChange(MobileWorkspaceGitStatusEntry item, bool stage) =>
    item.status != 'conflict' &&
    item.status != 'renamed' &&
    (stage ? item.unstaged || item.untracked : item.staged);

bool sameGitChange(
  MobileWorkspaceGitStatusEntry left,
  MobileWorkspaceGitStatusEntry right,
) =>
    left.relativePath == right.relativePath &&
    left.status == right.status &&
    left.staged == right.staged &&
    left.unstaged == right.unstaged &&
    left.untracked == right.untracked;

/// Recheck observed path/area/status membership, not just the number of files.
/// The Host still stages the CURRENT working files; this is not a byte-level
/// working tree CAS. The Host validates each path and writes one index.
bool matchesGitBatchSelection(
  Iterable<MobileWorkspaceGitStatusEntry> observed,
  MobileWorkspaceGitStatus current, {
  required bool stage,
}) {
  final entries = observed.toList(growable: false);
  if (entries.isEmpty ||
      entries.length > 200 ||
      entries.map((item) => item.relativePath).toSet().length !=
          entries.length) {
    return false;
  }
  final currentByPath = <String, List<MobileWorkspaceGitStatusEntry>>{};
  for (final item in current.items) {
    currentByPath.putIfAbsent(item.relativePath, () => []).add(item);
  }
  return entries.every((item) {
    final matches = currentByPath[item.relativePath];
    return isSelectableGitChange(item, stage) &&
        matches != null &&
        matches.length == 1 &&
        isSelectableGitChange(matches.single, stage) &&
        sameGitChange(item, matches.single);
  });
}
