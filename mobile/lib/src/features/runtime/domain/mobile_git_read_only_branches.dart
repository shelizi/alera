import 'mobile_git_branch_management.dart';

/// An authoritative management read rejected a known Git state after finding
/// the selected repository. It is not an authorization or transport error.
final class MobileGitBranchManagementState implements Exception {
  const MobileGitBranchManagementState._();

  static MobileGitBranchManagementState? fromHostState(StateError error) =>
      switch (error.message) {
        'Registered branch differs from Git HEAD; refresh workspace' ||
        'Select a workspace with an attached branch' ||
        'Finish the Git operation in the linked worktree' ||
        'Worktree HEAD is not a local branch' =>
          const MobileGitBranchManagementState._(),
        _ => null,
      };
}

/// Display-only data. A history ref never carries branch management proof.
final class MobileReadOnlyLocalBranch {
  const MobileReadOnlyLocalBranch({required this.name, required this.oid});

  final String name;
  final String oid;
  static final _oidPattern = RegExp(r'^[0-9a-f]{40}$');

  static List<MobileReadOnlyLocalBranch> fromLocalHistory(
    Map<String, Object?> response,
  ) {
    final refs = response['refs'];
    final commits = response['commits'];
    if (response['branchScope'] != 'local' ||
        response['paged'] == true ||
        response['unchanged'] == true ||
        response.containsKey('historyDelta') ||
        response['nextCursor'] != null ||
        response['snapshot'] != null ||
        response['selectedBranch'] != null ||
        response['selectedTag'] != null ||
        refs is! List ||
        refs.length > mobileBranchCatalogLimit ||
        commits is! List ||
        commits.length > 1 ||
        commits.any(
          (item) =>
              item is! Map ||
              item['id'] is! String ||
              !_oidPattern.hasMatch(item['id'] as String),
        )) {
      throw const FormatException('Invalid local branch history receipt.');
    }
    final rows = <MobileReadOnlyLocalBranch>[];
    final seen = <String>{};
    for (final row in refs) {
      if (row is! Map ||
          row['remote'] != false ||
          row['name'] is! String ||
          row['commitId'] is! String) {
        throw const FormatException('Invalid local branch history ref.');
      }
      final name = row['name'] as String;
      final oid = row['commitId'] as String;
      if (!validMobileLocalBranchName(name) ||
          !_oidPattern.hasMatch(oid) ||
          !seen.add(name)) {
        throw const FormatException('Invalid local branch history ref.');
      }
      rows.add(MobileReadOnlyLocalBranch(name: name, oid: oid));
    }
    return List.unmodifiable(rows);
  }
}
