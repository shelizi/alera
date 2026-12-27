import 'package:alera_mobile/remote_client.dart';

/// What the loaded parts of two histories say about where they separated.
/// [sure] is false while commits that are not loaded could change it.
typedef MergeBase = ({String? commit, bool sure});

/// Both lists are the start of the history of one branch, with every commit
/// above its parents.
MergeBase findMergeBase(
  List<MobileWorkspaceGitCommit> base,
  List<MobileWorkspaceGitCommit> head,
) {
  final loaded = {for (final commit in base) commit.id};
  final open = {
    for (final commit in base)
      for (final parent in commit.parents)
        if (!loaded.contains(parent)) parent,
  };
  // The first shared commit has no newer shared one below it in the list.
  final found = head
      .where((commit) => loaded.contains(commit.id) || open.contains(commit.id))
      .firstOrNull
      ?.id;
  if (found == null) return (commit: null, sure: false);
  final listed = {for (final commit in head) commit.id};
  return (
    commit: found,
    // Nothing above it can be reached through commits listed after it.
    sure:
        found == head.first.id ||
        found == base.first.id ||
        open.every(listed.contains),
  );
}
