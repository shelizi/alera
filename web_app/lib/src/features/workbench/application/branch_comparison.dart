import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/domain/merge_base.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';

/// Finds what [head] changed since it separated from [base]. The Host compares
/// two commits but does not say where two branches separated, so that is looked
/// up in their histories.
Future<WorkbenchDocument> compareBranches(
  MobileRuntimeClient client,
  String workspaceId, {
  required MobileGitSelectedBranch base,
  required MobileGitSelectedBranch head,
}) async {
  Future<MobileWorkspaceGitHistory> read(
    MobileGitSelectedBranch branch, [
    MobileWorkspaceGitHistory? shown,
  ]) async {
    final page = await client.loadWorkspaceGitHistoryPage(
      workspaceId,
      scope: .all,
      selectedBranch: branch,
      cursor: shown?.nextCursor,
      limit: 100,
    );
    return shown == null ? page : appendMobileGitHistoryPage(shown, page);
  }

  var (ours, theirs) = await (read(base), read(head)).wait;
  while (true) {
    final found = findMergeBase(ours.commits, theirs.commits);
    final moreOurs = ours.nextCursor != null;
    final moreTheirs = theirs.nextCursor != null;
    if (found.commit case final commit?
        when found.sure || !moreOurs && !moreTheirs) {
      return WorkbenchDocument.comparison(
        base: base.name,
        head: head.name,
        commit: theirs.commits.first.id,
        baseCommit: commit,
      );
    }
    if (!moreOurs && !moreTheirs) {
      throw ours.truncated == true || theirs.truncated == true
          ? StateError(
              'These branches separated too long ago to be compared here.',
            )
          : StateError(
              'Could not find a common Git ancestor for these branches.',
            );
    }
    // Once a shared commit is known, more of the second history proves it.
    final nextTheirs = moreTheirs;
    final nextOurs = moreOurs && (found.commit == null || !moreTheirs);
    (ours, theirs) = await (
      nextOurs ? read(base, ours) : Future.value(ours),
      nextTheirs ? read(head, theirs) : Future.value(theirs),
    ).wait;
  }
}
