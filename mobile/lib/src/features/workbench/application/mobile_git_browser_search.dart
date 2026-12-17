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
    // The query is an AND of literal terms. Case, whitespace, duplicate
    // terms and term order do not change its result.
    final terms = _terms(query).toSet().toList()..sort();
    final sameTerms = _equalTerms(_previousTerms, terms);
    final previous = _source;
    if (identical(previous, commits) && sameTerms) {
      lastScannedRows = 0;
      return _previousMatches;
    }
    if (!identical(previous, commits)) {
      final old = _texts;
      _texts = Map.identity();
      _units = 0;
      // Verified pages and rewrites retain unchanged immutable commit
      // objects. Re-evaluate only new objects for an unchanged query.
      final reuseMatches = previous != null && sameTerms && terms.isNotEmpty;
      final known = reuseMatches
          ? (Set<MobileWorkspaceGitCommit>.identity()..addAll(previous))
          : null;
      final matched = reuseMatches
          ? (Set<MobileWorkspaceGitCommit>.identity()..addAll(_previousMatches))
          : null;
      final matches = <MobileWorkspaceGitCommit>[];
      lastScannedRows = 0;
      for (final row in commits) {
        final text = old[row];
        if (text != null) _remember(row, text);
        if (known != null) {
          if (known.contains(row)) {
            if (matched!.contains(row)) matches.add(row);
          } else {
            lastScannedRows++;
            if (_matches(row, terms)) matches.add(row);
          }
        }
      }
      _source = commits;
      if (reuseMatches) {
        _previousTerms = terms;
        _previousMatches = List.unmodifiable(matches);
        return _previousMatches;
      }
      _previousTerms = const [];
      _previousMatches = commits;
    }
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
      if (_matches(row, terms)) matches.add(row);
    }
    _previousTerms = terms;
    _previousMatches = List.unmodifiable(matches);
    return _previousMatches;
  }

  static bool _equalTerms(List<String> left, List<String> right) {
    if (left.length != right.length) return false;
    for (var i = 0; i < left.length; i++) {
      if (left[i] != right[i]) return false;
    }
    return true;
  }

  bool _matches(MobileWorkspaceGitCommit row, List<String> terms) {
    var text = _texts[row];
    if (text == null) {
      text = _commitText(row);
      _remember(row, text);
    }
    return terms.every(text.contains);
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

enum MobileGitChangedFileStatus {
  all,
  added,
  modified,
  deleted,
  renamed,
  copied;

  bool matches(MobileWorkspaceGitChangedFile file) =>
      this == all || file.status == name;
}

/// Retain original paths and ordering. Renames are searchable by either path.
String _changedFileText(MobileWorkspaceGitChangedFile file) => [
  file.relativePath,
  file.status,
  file.oldPath ?? '',
  file.newPath ?? '',
].join('\n').toLowerCase();

List<MobileWorkspaceGitChangedFile> filterMobileGitChangedFiles(
  List<MobileWorkspaceGitChangedFile> files,
  String query, {
  MobileGitChangedFileStatus status = MobileGitChangedFileStatus.all,
}) {
  final terms = _terms(query);
  if (terms.isEmpty && status == MobileGitChangedFileStatus.all) return files;
  return [
    for (final file in files)
      if (status.matches(file) && terms.every(_changedFileText(file).contains))
        file,
  ];
}

/// Bounded screen-local search memo. Only the exact current comparison
/// generation is retained; new lists reset both text and match caches.
class MobileGitChangedFileSearch {
  static const maxRows = 200;
  static const maxCodeUnits = 256 * 1024;
  List<MobileWorkspaceGitChangedFile>? _source;
  final _texts = Map<MobileWorkspaceGitChangedFile, String>.identity();
  List<String> _previousTerms = const [];
  MobileGitChangedFileStatus? _previousStatus;
  List<MobileWorkspaceGitChangedFile> _matches = const [];
  int _units = 0;
  int lastScannedRows = 0;
  int get cachedCodeUnits => _units;

  List<MobileWorkspaceGitChangedFile> filter(
    List<MobileWorkspaceGitChangedFile> files,
    String query, {
    MobileGitChangedFileStatus status = MobileGitChangedFileStatus.all,
  }) {
    if (!identical(_source, files)) {
      _source = files;
      _texts.clear();
      _units = 0;
      _previousTerms = const [];
      _previousStatus = null;
      _matches = files;
    }
    final terms = _terms(query).toSet().toList()..sort();
    if (status == _previousStatus &&
        MobileGitCommitSearch._equalTerms(_previousTerms, terms)) {
      lastScannedRows = 0;
      return _matches;
    }
    if (terms.isEmpty && status == MobileGitChangedFileStatus.all) {
      _previousTerms = const [];
      _previousStatus = status;
      _matches = files;
      lastScannedRows = 0;
      return files;
    }
    final narrows =
        status == _previousStatus &&
        _previousTerms.isNotEmpty &&
        _previousTerms.every((old) => terms.any((term) => term.contains(old)));
    final candidates = narrows ? _matches : files;
    lastScannedRows = candidates.length;
    final matches = <MobileWorkspaceGitChangedFile>[];
    for (final file in candidates) {
      if (!status.matches(file)) continue;
      var text = _texts[file];
      if (text == null) {
        text = _changedFileText(file);
        if (_texts.length < maxRows && _units + text.length <= maxCodeUnits) {
          _texts[file] = text;
          _units += text.length;
        }
      }
      if (terms.every(text.contains)) matches.add(file);
    }
    _previousTerms = terms;
    _previousStatus = status;
    return _matches = List.unmodifiable(matches);
  }
}
