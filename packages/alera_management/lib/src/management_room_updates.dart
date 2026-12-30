import 'management_agent_client.dart';

String? _idOf(Object? item) => switch (item) {
  {'id': final String id} => id,
  {'projectId': final String id} => id,
  _ => null,
};

/// Makes the new answer out of the [old] one, or throws when they do not
/// belong together. `room_updates.rs` of the Host writes these changes.
Object? managementWithChange(Object? old, ManagementJson change) {
  if (change.containsKey('value')) return change['value'];
  if (change['items'] case final List<Object?> items) {
    final before = old! as List<Object?>;
    final known = {
      for (final item in before.followedBy(items)) _idOf(item)!: item,
    };
    final order = change['order'] as List<Object?>?;
    return [
      for (final id in order ?? before.map(_idOf))
        known.containsKey(id)
            ? known[id]
            : throw const FormatException('Unknown room item'),
    ];
  }
  final fields = {...old! as ManagementJson};
  for (final MapEntry(:key, :value) in managementJson(change['keys']).entries) {
    fields[key] = managementWithChange(fields[key], managementJson(value));
  }
  for (final key in change['gone'] as List<Object?>? ?? const []) {
    fields.remove(key);
  }
  return fields;
}

/// The last answers about the group chat, so the Host only sends what changed.
class ManagementRoomCopies {
  static const _max = 8;
  bool _on = false;

  /// Whether the Host has said if it can send only what changed.
  bool get knowsHost => _knowsHost;
  bool _knowsHost = false;
  final _of = <String, ({String version, ManagementJson answer})>{};

  /// The Host may be another one, such as after a new connection.
  void forget() {
    _on = false;
    _knowsHost = false;
    _of.clear();
  }

  /// The whole answer to [method].
  Future<ManagementJson> read(
    ManagementAgentClient client,
    String method, [
    ManagementJson payload = const {},
  ]) async {
    final key = '$method $payload';
    // A program that starts again knows nothing of it, so it is asked twice.
    for (var again = false; ; again = true) {
      final known = _of[key];
      final ManagementJson answer;
      try {
        answer = await client.request(method, {
          ...payload,
          if (_on) 'have': known?.version ?? '',
        });
      } catch (_) {
        // An older Host does not know the field.
        forget();
        rethrow;
      }
      final whole = _whole(known, answer);
      if (whole == null) {
        _of.remove(key);
        if (again) throw const FormatException('Invalid room change');
        continue;
      }
      _of.remove(key);
      if (answer['version'] case final String version) {
        _of[key] = (version: version, answer: whole);
        if (_of.length > _max) _of.remove(_of.keys.first);
      }
      if (method == 'rooms') {
        _knowsHost = true;
        _on = switch (whole['room']) {
          {'features': final List<Object?> features} => features.contains(
            'updates',
          ),
          _ => false,
        };
      }
      return whole;
    }
  }

  static ManagementJson? _whole(
    ({String version, ManagementJson answer})? known,
    ManagementJson answer,
  ) {
    final base = answer['base'];
    if (base == null) return answer;
    if (known == null || known.version != base) return null;
    if (answer['change'] case final change?) {
      try {
        return managementWithChange(known.answer, managementJson(change))
            as ManagementJson;
      } catch (_) {
        return null;
      }
    }
    return answer['version'] == base ? known.answer : null;
  }
}
