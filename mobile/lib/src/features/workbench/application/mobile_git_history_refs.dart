import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';

/// Presentation-only reference labels. Keep unchanged reference groups across
/// verified pages and build their strings lazily for visible commits.
class MobileGitHistoryRefs {
  MobileWorkspaceGitHistory? _history;
  List<MobileWorkspaceGitRef> _refs = const [];
  Map<String, List<MobileWorkspaceGitRef>> _byCommit = const {};
  final _labels = <String, MobileGitRefLabel>{};
  int _unloaded = 0;

  bool get hasRefs => _byCommit.isNotEmpty;
  int get unloaded => _unloaded;

  void clear() {
    _history = null;
    _refs = const [];
    _byCommit = const {};
    _labels.clear();
    _unloaded = 0;
  }

  void update(MobileWorkspaceGitHistory history) {
    final previous = _history;
    if (identical(previous, history)) return;
    final sameRefs = _sameRefs(_refs, history.refs);
    if (!sameRefs) {
      // Preserve the supplied reference order and all favorite/remote flags.
      // Copy even mutable list containers supplied by older clients.
      _refs = List.unmodifiable(history.refs);
      final grouped = <String, List<MobileWorkspaceGitRef>>{};
      for (final ref in _refs) {
        (grouped[ref.commitId] ??= []).add(ref);
      }
      _byCommit = grouped;
      _labels.clear();
    }
    if (!sameRefs || !identical(previous?.commits, history.commits)) {
      if (_refs.isEmpty) {
        _unloaded = 0;
      } else {
        final ids = history.commits.map((commit) => commit.id).toSet();
        _unloaded = _refs.where((ref) => !ids.contains(ref.commitId)).length;
      }
    }
    _history = history;
  }

  static bool _sameRefs(
    List<MobileWorkspaceGitRef> a,
    List<MobileWorkspaceGitRef> b,
  ) {
    if (a.length != b.length) return false;
    for (var i = 0; i < a.length; i++) {
      final left = a[i];
      final right = b[i];
      if (left.name != right.name ||
          left.commitId != right.commitId ||
          left.remote != right.remote ||
          left.favorite != right.favorite) {
        return false;
      }
    }
    return true;
  }

  MobileGitRefLabel? labelFor(String commitId) {
    final refs = _byCommit[commitId];
    if (refs == null) return null;
    return _labels.putIfAbsent(
      commitId,
      () => MobileGitRefLabel(
        refs.map((ref) => '${ref.favorite ? '★ ' : ''}${ref.name}').join(' · '),
        refs
            .map((ref) => '${ref.remote ? 'Remote' : 'Local'}: ${ref.name}')
            .join('\n'),
      ),
    );
  }
}

class MobileGitRefLabel {
  const MobileGitRefLabel(this.label, this.tooltip);
  final String label;
  final String tooltip;
}
