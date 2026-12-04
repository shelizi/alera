import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';

bool _matches(Iterable<String> fields, String query) {
  final terms = query.trim().toLowerCase().split(RegExp(r'\s+'));
  final text = fields.join('\n').toLowerCase();
  return terms.every(text.contains);
}

/// Search only the loaded HEAD-reachable history, not arbitrary Git refs.
List<MobileWorkspaceGitCommit> filterMobileGitCommits(
  List<MobileWorkspaceGitCommit> commits,
  String query,
) {
  if (query.trim().isEmpty) return commits;
  return [
    for (final commit in commits)
      if (_matches([
        commit.id,
        commit.summary,
        commit.message,
        commit.author,
      ], query))
        commit,
  ];
}

/// Retain original paths and ordering. Renames are searchable by either path.
List<MobileWorkspaceGitChangedFile> filterMobileGitChangedFiles(
  List<MobileWorkspaceGitChangedFile> files,
  String query,
) {
  if (query.trim().isEmpty) return files;
  return [
    for (final file in files)
      if (_matches([
        file.relativePath,
        file.status,
        file.oldPath ?? '',
        file.newPath ?? '',
      ], query))
        file,
  ];
}
