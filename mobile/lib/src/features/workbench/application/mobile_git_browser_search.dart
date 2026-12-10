import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';

List<String> _terms(String query) {
  final normalized = query.trim().toLowerCase();
  return normalized.isEmpty ? const [] : normalized.split(RegExp(r'\s+'));
}

String _commitText(MobileWorkspaceGitCommit commit) => [
  commit.id,
  commit.summary,
  commit.message,
  commit.author,
].join('\n').toLowerCase();

/// Search only the loaded HEAD-reachable history, not arbitrary Git refs.
List<MobileWorkspaceGitCommit> filterMobileGitCommits(
  List<MobileWorkspaceGitCommit> commits,
  String query,
) {
  final terms = _terms(query);
  if (terms.isEmpty) return commits;
  return [
    for (final commit in commits)
      if (terms.every(_commitText(commit).contains)) commit,
  ];
}

/// Bounded search memo for a single loaded history view. Cache normalization
/// by immutable row identity, and refine only prior matches when all old
/// terms are implied by the new query. Deletion/replacement broadens safely.
class MobileGitCommitSearch {
  static const maxCodeUnits = 512 * 1024;
  static const maxRows = 1000;
  Map<MobileWorkspaceGitCommit, String> _texts = Map.identity();
  List<MobileWorkspaceGitCommit>? _source;
  List<String> _previousTerms = const [];
  List<MobileWorkspaceGitCommit> _previousMatches = const [];
  int _units = 0;
  int get cachedRows => _texts.length;
  int get cachedCodeUnits => _units;
  int lastScannedRows = 0;

  void clear() {
    _texts.clear();
    _source = null;
    _previousTerms = const [];
    _previousMatches = const [];
    _units = 0;
    lastScannedRows = 0;
  }

  List<MobileWorkspaceGitCommit> filter(
    List<MobileWorkspaceGitCommit> commits,
    String query,
  ) {
    if (!identical(_source, commits)) {
      final old = _texts;
      _texts = Map.identity();
      _units = 0;
      for (final row in commits) {
        final text = old[row];
        if (text != null) _remember(row, text);
      }
      _source = commits;
      _previousTerms = const [];
      _previousMatches = commits;
    }
    final terms = _terms(query);
    if (terms.isEmpty) {
      _previousTerms = const [];
      _previousMatches = commits;
      lastScannedRows = 0;
      return commits;
    }
    final narrows =
        _previousTerms.isNotEmpty &&
        _previousTerms.every((old) => terms.any((term) => term.contains(old)));
    final candidates = narrows ? _previousMatches : commits;
    lastScannedRows = candidates.length;
    final matches = <MobileWorkspaceGitCommit>[];
    for (final row in candidates) {
      var text = _texts[row];
      if (text == null) {
        text = _commitText(row);
        _remember(row, text);
      }
      if (terms.every(text.contains)) matches.add(row);
    }
    _previousTerms = terms;
    _previousMatches = List.unmodifiable(matches);
    return _previousMatches;
  }

  void _remember(MobileWorkspaceGitCommit row, String text) {
    if (_texts.containsKey(row) ||
        _texts.length >= maxRows ||
        _units + text.length > maxCodeUnits) {
      return;
    }
    _texts[row] = text;
    _units += text.length;
  }
}

/// Retain original paths and ordering. Renames are searchable by either path.
List<MobileWorkspaceGitChangedFile> filterMobileGitChangedFiles(
  List<MobileWorkspaceGitChangedFile> files,
  String query,
) {
  final terms = _terms(query);
  if (terms.isEmpty) return files;
  return [
    for (final file in files)
      if (terms.every(
        [
          file.relativePath,
          file.status,
          file.oldPath ?? '',
          file.newPath ?? '',
        ].join('\n').toLowerCase().contains,
      ))
        file,
  ];
}
