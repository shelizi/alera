import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/domain/merged_branches.dart';

/// Which commits to read: those of a [scope], or of one [branch] in it.
typedef HistoryView = ({
  MobileGitBranchScope scope,
  String? branch,
  bool remote,
});

const HistoryView headHistory = (scope: .head, branch: null, remote: false);
const HistoryView allHistory = (scope: .all, branch: null, remote: false);
const HistoryView favoriteHistory = (
  scope: .favorites,
  branch: null,
  remote: false,
);

HistoryView branchHistory(String name, {required bool remote}) =>
    (scope: .all, branch: name, remote: remote);

/// What the commit graph shows. Kept for each workspace across a reload.
class const GraphOptions({
  final HistoryView view = allHistory,

  /// Whether [headHistory] was chosen as `HEAD` and not as the current branch.
  /// Both show the same commits.
  final bool head = false,
  final MergedBranches merged = MergedBranches.showAll,

  /// The branch that decides what is merged. Null follows the current one.
  final String? mergedInto,
}) {
  factory fromJson(Object json) {
    // What the page kept before there were more choices.
    if (json == 'head') return const GraphOptions(view: headHistory);
    final values = json as Map<String, Object?>;
    final branch = values['branch'] as String?;
    return GraphOptions(
      view: (
        scope: MobileGitBranchScope.values.byName(values['scope']! as String),
        branch: branch,
        remote: values['remote'] == true,
      ),
      head: values['head'] == true,
      merged: MergedBranches.values.asNameMap()[values['merged']] ?? .showAll,
      mergedInto: values['mergedInto'] as String?,
    );
  }

  Map<String, Object?> toJson() => {
    'scope': view.scope.name,
    'branch': ?view.branch,
    if (view.remote) 'remote': true,
    if (head) 'head': true,
    'merged': merged.name,
    'mergedInto': ?mergedInto,
  };

  /// Whether several branches are shown. Only then some can be left out.
  bool get manyBranches => view == allHistory || view == favoriteHistory;

  bool get hidesMerged => manyBranches && merged != .showAll;

  GraphOptions show(HistoryView view, {bool head = false}) => GraphOptions(
    view: view,
    head: head,
    merged: merged,
    mergedInto: mergedInto,
  );

  GraphOptions showMerged(MergedBranches merged) => GraphOptions(
    view: view,
    head: head,
    merged: merged,
    mergedInto: mergedInto,
  );

  GraphOptions mergeInto(String? branch) =>
      GraphOptions(view: view, head: head, merged: merged, mergedInto: branch);
}
