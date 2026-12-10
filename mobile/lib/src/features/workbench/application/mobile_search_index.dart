/// Search documents belong to a mounted snapshot, not a persisted index.
/// Normalize each eligible document once, split query terms once, and narrow
/// candidates only when every old term is implied by a new one. Oversized
/// documents use the same exact matching rules without being retained.
class MobileSearchIndex<T> {
  MobileSearchIndex(Iterable<T> entries, this._document)
    : entries = List.unmodifiable(entries);

  static const maxDocumentCodeUnits = 128 * 1024;
  static const maxCachedCodeUnits = 2 * 1024 * 1024;
  static final _whitespace = RegExp(r'\s+');

  final List<T> entries;
  final String Function(T) _document;
  final _documents = <int, String>{};
  int _cachedCodeUnits = 0;
  List<String> _lastTerms = const [];
  List<int>? _lastIndices;
  List<T>? _lastResults;
  int lastCandidateCount = 0;

  int get cachedDocumentCount => _documents.length;
  int get cachedCodeUnits => _cachedCodeUnits;

  static List<String> terms(String query) => query
      .toLowerCase()
      .split(_whitespace)
      .where((term) => term.isNotEmpty)
      .toList(growable: false);

  String _text(int index) {
    final cached = _documents[index];
    if (cached != null) return cached;
    final text = _document(entries[index]).toLowerCase();
    if (text.length <= maxDocumentCodeUnits &&
        _cachedCodeUnits + text.length <= maxCachedCodeUnits) {
      _documents[index] = text;
      _cachedCodeUnits += text.length;
    }
    return text;
  }

  List<T> search(String query) {
    final nextTerms = terms(query);
    if (nextTerms.isEmpty) {
      _lastTerms = const [];
      _lastIndices = null;
      _lastResults = null;
      lastCandidateCount = 0;
      return entries;
    }
    if (_lastResults != null &&
        nextTerms.length == _lastTerms.length &&
        List.generate(
          nextTerms.length,
          (i) => nextTerms[i] == _lastTerms[i],
        ).every((same) => same)) {
      lastCandidateCount = 0;
      return _lastResults!;
    }
    final narrowing =
        _lastIndices != null &&
        _lastTerms.every((old) => nextTerms.any((term) => term.contains(old)));
    final candidates = narrowing
        ? _lastIndices!
        : Iterable<int>.generate(entries.length);
    lastCandidateCount = 0;
    final matching = <int>[];
    for (final i in candidates) {
      lastCandidateCount++;
      final text = _text(i);
      if (nextTerms.every(text.contains)) matching.add(i);
    }
    _lastTerms = nextTerms;
    _lastIndices = matching;
    return _lastResults = List.unmodifiable([
      for (final i in matching) entries[i],
    ]);
  }
}
