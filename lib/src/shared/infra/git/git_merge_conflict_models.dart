/// Snapshot of the three Git index stages and current worktree text for a
/// single unresolved merge conflict. Missing stages indicate deletion or
/// addition on one side.
class const GitMergeConflictPreview({
  final String? base,
  final String? ours,
  final String? theirs,
  final String? worktree,
  final bool isBinary = false,
  final bool isSpecial = false,
}) {
  bool get hasDeletedSide =>
      !isBinary && !isSpecial && (ours == null || theirs == null);

  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      other is GitMergeConflictPreview &&
          base == other.base &&
          ours == other.ours &&
          theirs == other.theirs &&
          worktree == other.worktree &&
          isBinary == other.isBinary &&
          isSpecial == other.isSpecial;

  @override
  int get hashCode =>
      Object.hash(base, ours, theirs, worktree, isBinary, isSpecial);
}
