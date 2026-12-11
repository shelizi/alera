import 'package:alera/src/shared/infra/git/git_diff_models.dart';

/// Only already loaded commits in the visible graph projection. No Git query.
/// Whole records are retained, never partial commit messages.
String projectMcpGitHistory(
  Iterable<GitHistoryItem> commits, {
  required bool hasMore,
  required bool pageFailed,
  int maxChars = 2 * 1024 * 1024,
}) {
  const omitted =
      '[Snapshot size limit reached; later loaded commits omitted]\n';
  const header = '[Loaded Git History rows; not a repository-wide search]\n';
  final budget = maxChars - omitted.length - 128;
  if (budget < header.length) return '';
  final text = StringBuffer(header);
  final seen = <String>{};
  var truncated = false;
  for (final commit in commits) {
    if (!seen.add(commit.id)) continue;
    final row = StringBuffer('\nCommit: ${commit.id}\n')
      ..writeln('Subject: ${commit.subject}')
      ..writeln('Parents: ${commit.parentIds.join(' ')}');
    if (commit.author case final author?) row.writeln('Author: $author');
    if (commit.timestamp case final timestamp?) {
      row.writeln('Date: ${timestamp.toIso8601String()}');
    }
    for (final ref in commit.references) {
      row.writeln('Ref: ${ref.name} (${ref.id})');
    }
    if (commit.message != commit.subject) {
      row.writeln('Message:');
      row.writeln(commit.message);
    }
    if (text.length + row.length > budget) {
      truncated = true;
      break;
    }
    text.write(row);
  }
  if (truncated) text.write(omitted);
  if (hasMore || pageFailed) {
    text.writeln('[More history may exist; unloaded commits not searched]');
  }
  return text.toString();
}
