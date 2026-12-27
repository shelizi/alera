import 'package:alera_mobile/remote_client.dart';

/// What to do with branches that another one already contains.
enum MergedBranches(final String label) {
  showAll('Show All'),
  hideNames('Hide Merged Names'),
  hideGraph('Hide Merged Graph'),
}

typedef CommitParents = Map<String, List<String>>;

CommitParents parentsOf(Iterable<MobileWorkspaceGitCommit> commits) => {
  for (final commit in commits) commit.id: commit.parents,
};

/// [tip] and the commits before it, as far as [parents] knows them.
///
/// In a list with every commit above its parents this is exact for the listed
/// commits: whatever leads from [tip] to one of them is listed above it.
Set<String> reachableFrom(String tip, CommitParents parents) {
  final reached = <String>{};
  final left = [tip];
  while (left.isNotEmpty) {
    final id = left.removeLast();
    if (reached.add(id)) left.addAll(parents[id] ?? const []);
  }
  return reached;
}

/// Draws all commits in [reached] on one lane, in the order they are listed,
/// so that the branches merged there take no lanes of their own. No commit is
/// left out.
List<MobileWorkspaceGitCommit> onOneLane(
  List<MobileWorkspaceGitCommit> commits,
  Set<String> reached,
) {
  final lane = [
    for (final commit in commits)
      if (reached.contains(commit.id)) commit.id,
  ];
  if (lane.isEmpty) return commits;
  final next = {
    for (var index = 0; index + 1 < lane.length; index++)
      lane[index]: lane[index + 1],
  };
  return [
    for (final commit in commits)
      if (reached.contains(commit.id))
        MobileWorkspaceGitCommit(
          id: commit.id,
          parents: [?next[commit.id] ?? commit.parents.firstOrNull],
          summary: commit.summary,
          message: commit.message,
          author: commit.author,
          timestamp: commit.timestamp,
        )
      else
        commit,
  ];
}
