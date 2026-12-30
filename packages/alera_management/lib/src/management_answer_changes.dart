/// Whether two answers of the Host say the same.
bool managementSameAnswer(Object? a, Object? b) {
  if (identical(a, b)) return true;
  if (a is Map && b is Map) {
    if (a.length != b.length) return false;
    for (final MapEntry(:key, :value) in a.entries) {
      if (!b.containsKey(key) || !managementSameAnswer(value, b[key])) {
        return false;
      }
    }
    return true;
  }
  if (a is List && b is List) {
    if (a.length != b.length) return false;
    for (var i = 0; i < a.length; i++) {
      if (!managementSameAnswer(a[i], b[i])) return false;
    }
    return true;
  }
  return a == b;
}

/// Whether two answers about one conversation look the same on screen. How long
/// a turn runs is only read once, so only whether it is known counts. Sync
/// cursors are not drawn and are compared by the sync controller directly.
bool managementSameStatus(Map<String, Object?> a, Map<String, Object?> b) {
  Object? shown(Map<String, Object?> view) => {
    ...view,
    if (view['live'] case final Map<Object?, Object?> live)
      'live': {
        for (final entry in live.entries)
          if (entry.key != 'latestCursor' &&
              entry.key != 'historySavedThroughCursor')
            entry.key: entry.value,
        'turnElapsedMs': live['turnElapsedMs'] != null,
      },
  };
  return managementSameAnswer(shown(a), shown(b));
}
