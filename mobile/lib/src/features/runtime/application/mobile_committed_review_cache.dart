import 'package:alera_mobile/src/features/runtime/domain/mobile_committed_ai_review.dart';

/// Process-memory reuse for results returned by one live authenticated client.
/// A newly connected client starts without review results, even if the Host
/// presents identical metadata. No patch or reusable generation request is kept.
class MobileCommittedReviewCache {
  MobileCommittedReviewCache({DateTime Function()? now})
    : _now = now ?? DateTime.now;

  static final _connectionCaches = Expando<MobileCommittedReviewCache>(
    'committed AI review results',
  );
  static const _maxEntries = 8;
  static const _maxRetainedBytes = 8 * 1024 * 1024;
  static const _maxAge = Duration(minutes: 30);

  static MobileCommittedReviewCache forClient(
    MobileCommittedAiReviewClient client,
  ) => _connectionCaches[client] ??= MobileCommittedReviewCache();

  final DateTime Function() _now;
  final List<_Entry> _entries = [];
  (String, String)? _scope;
  int _bytes = 0;

  (String, String) _workspace(MobileCommittedAiReviewPreparation preparation) =>
      (preparation.instanceId, preparation.selection.workspaceId);

  // Called only with the current, freshly validated Prepare reply. A queued
  // Run completion must never claim or switch the owning cache scope.
  MobileCommittedAiReviewResult? recall(
    MobileCommittedAiReviewPreparation preparation,
    String locale,
  ) {
    final scope = _workspace(preparation);
    if (_scope != scope) {
      clear();
      _scope = scope;
    }
    if (preparation.selection.workingTreeArea != null) return null;
    _pruneExpired();
    final index = _entries.indexWhere(
      (entry) =>
          entry.locale == locale &&
          preparation.matches(entry.result.preparation),
    );
    if (index < 0) return null;
    final entry = _entries.removeAt(index);
    _entries.add(entry);
    return entry.result;
  }

  void remember(
    MobileCommittedAiReviewPreparation confirmed,
    String locale,
    MobileCommittedAiReviewResult result,
  ) {
    if (_scope != _workspace(confirmed) ||
        confirmed.selection.workingTreeArea != null ||
        !confirmed.matches(result.preparation)) {
      return;
    }
    _pruneExpired();
    final bytes = _estimateResultBytes(result, locale);
    if (bytes > _maxRetainedBytes) return;
    _removeWhere(
      (entry) =>
          entry.locale == locale && confirmed.matches(entry.result.preparation),
    );
    while (_entries.length >= _maxEntries ||
        _bytes + bytes > _maxRetainedBytes) {
      _bytes -= _entries.removeAt(0).bytes;
    }
    _entries.add((
      result: result,
      locale: locale,
      bytes: bytes,
      recordedAt: _now(),
    ));
    _bytes += bytes;
  }

  void forget(MobileCommittedAiReviewPreparation preparation) =>
      _removeWhere((entry) => preparation.matches(entry.result.preparation));

  void clear() {
    _entries.clear();
    _scope = null;
    _bytes = 0;
  }

  void _pruneExpired() {
    final now = _now();
    _removeWhere((entry) {
      final age = now.difference(entry.recordedAt);
      return age.isNegative || age >= _maxAge;
    });
  }

  void _removeWhere(bool Function(_Entry) shouldRemove) {
    _entries.removeWhere((entry) {
      if (!shouldRemove(entry)) return false;
      _bytes -= entry.bytes;
      return true;
    });
  }

  static int _estimateResultBytes(
    MobileCommittedAiReviewResult result,
    String locale,
  ) {
    int string(String value) => 64 + value.length * 2;
    final preparation = result.preparation;
    var bytes =
        2048 +
        string(locale) +
        string(preparation.instanceId) +
        string(preparation.diffSha256) +
        string(preparation.reviewToken) +
        string(preparation.agent) +
        string(preparation.model) +
        string(preparation.reasoning ?? '') +
        string(preparation.selection.workspaceId) +
        string(preparation.selection.baseCommit ?? '') +
        string(preparation.selection.targetCommit ?? '') +
        string(preparation.selection.relativePath ?? '');
    if (preparation.selection.selectedTag case final tag?) {
      bytes += string(tag.toJson().toString());
    }
    switch (result) {
      case MobileReadingDiffResult():
        return bytes + string(result.summary) + string(result.readingDiff);
      case MobileCodeReviewResult():
        for (final summary in result.summaries) {
          bytes += string(summary);
        }
        for (final finding in result.findings) {
          bytes +=
              128 +
              string(finding.path) +
              string(finding.title) +
              string(finding.explanation) +
              string(finding.evidence) +
              string(finding.suggestion);
        }
        return bytes;
      case MobileWorkingTreeReadingDiffResult():
        // Working-tree snapshots are deliberately excluded, even if unchanged.
        return _maxRetainedBytes + 1;
    }
  }
}

typedef _Entry = ({
  MobileCommittedAiReviewResult result,
  String locale,
  int bytes,
  DateTime recordedAt,
});
