/// Keeps a line that repeats within a short time from filling the log.
class RepeatedLogGate {
  RepeatedLogGate({
    this.window = const Duration(minutes: 1),
    DateTime Function() now = DateTime.now,
  }) : _now = now;

  final Duration window;
  final DateTime Function() _now;
  final Map<String, ({DateTime written, int left})> _entries = {};

  /// How many like it were left out since the last written one, or null when
  /// this one is left out too.
  int? admit(String key) {
    final now = _now();
    final entry = _entries[key];
    if (entry != null && now.difference(entry.written) < window) {
      _entries[key] = (written: entry.written, left: entry.left + 1);
      return null;
    }
    _entries[key] = (written: now, left: 0);
    return entry?.left ?? 0;
  }
}
