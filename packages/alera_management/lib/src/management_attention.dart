import 'dart:collection';

import 'management_session_cache.dart';

/// Local, bounded foreground indicator. The initial authorized snapshot is
/// a baseline, not a replay of historical notifications.
class ManagementAttention {
  static final _uuid = RegExp(
    r'^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$',
  );
  final _seen = LinkedHashMap<String, String>();
  final _unread = LinkedHashMap<String, String>();
  List<ManagementJson> _pending = [];
  bool _initialized = false;
  bool fresh = false;
  int get pendingCount =>
      fresh ? _pending.fold(0, (sum, row) => sum + (row['count'] as int)) : 0;
  int get unreadCount => fresh ? _unread.length : 0;
  String? get target => !fresh
      ? null
      : _pending.isNotEmpty
      ? _pending.first['managementSessionId'] as String
      : _unread.values.lastOrNull;

  /// How many approvals and new results wait in each conversation.
  Map<String, ({int pending, int results})> get waiting {
    if (!fresh) return const {};
    final results = <String, int>{};
    for (final id in _unread.values) {
      results[id] = (results[id] ?? 0) + 1;
    }
    final pending = {
      for (final row in _pending)
        row['managementSessionId'] as String: row['count'] as int,
    };
    return {
      for (final id in {...pending.keys, ...results.keys})
        id: (pending: pending[id] ?? 0, results: results[id] ?? 0),
    };
  }

  String get tooltip =>
      'Management Agent · $pendingCount pending · $unreadCount new results';
  static bool _id(Object? value) => value is String && _uuid.hasMatch(value);
  void invalidate({bool forget = false}) {
    fresh = false;
    _pending = [];
    if (forget) {
      _seen.clear();
      _unread.clear();
      _initialized = false;
    }
  }

  void acknowledge(String session) {
    _unread.removeWhere((_, id) => id == session);
  }

  void update(ManagementJson value) {
    final pending = managementItems(value['pendingSessions']);
    final results = managementItems(value['results']);
    if (value['version'] != 1 ||
        value['pendingSessions'] is! List ||
        value['results'] is! List ||
        pending.length > 256 ||
        results.length > 32 ||
        pending.any(
          (r) =>
              !_id(r['managementSessionId']) ||
              r['count'] is! int ||
              (r['count'] as int) <= 0 ||
              (r['count'] as int) > 128,
        ) ||
        pending.map((r) => r['managementSessionId']).toSet().length !=
            pending.length ||
        pending.fold<int>(0, (n, r) => n + (r['count'] as int)) !=
            value['pendingCount'] ||
        results.any(
          (r) =>
              !_id(r['managementSessionId']) ||
              !_id(r['actionId']) ||
              ![
                'applied',
                'failed',
                'uncertain',
                'delivered',
              ].contains(r['status']) ||
              ![null, 'turnEnded', 'interrupted'].contains(r['taskStatus']) ||
              r['taskSuccessVerified'] != false,
        ) ||
        results.map((r) => r['actionId']).toSet().length != results.length) {
      throw const FormatException('Invalid management attention');
    }
    for (final r in results.reversed) {
      final action = r['actionId'] as String;
      final session = r['managementSessionId'] as String;
      final key = '$session:${r['status']}:${r['taskStatus']}';
      final old = _seen.remove(action);
      if (_initialized && old != key) {
        _unread.remove(action);
        _unread[action] = session;
      }
      _seen[action] = key;
    }
    while (_seen.length > 256) {
      _seen.remove(_seen.keys.first);
    }
    while (_unread.length > 128) {
      _unread.remove(_unread.keys.first);
    }
    _pending = pending;
    _initialized = true;
    fresh = true;
  }
}
