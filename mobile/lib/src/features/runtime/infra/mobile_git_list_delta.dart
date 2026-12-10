import 'dart:convert';

import 'package:crypto/crypto.dart';

const mobileGitListDeltaCapability = 'mobileWorkspaceGitListDeltaV1';

/// Connection-local wire snapshots. Each response is a fresh Host read,
/// including permission metadata. The cache only compresses its transport.
class MobileGitListDeltaCache {
  MobileGitListDeltaCache({DateTime Function()? now})
    : _now = now ?? DateTime.now;
  final DateTime Function() _now;
  static const _maxEntries = 16;
  static const _maxBytes = 1024 * 1024;
  static const _maxAge = Duration(minutes: 5);
  static const _fingerprintBufferBytes = 8 * 1024;
  static final _snapshotPattern = RegExp(r'^[0-9a-f]{64}$');
  final _entries = <(String, String), _Snapshot>{};
  final _pending = <(String, String), Object>{};

  static Object? _canonical(Object? value) {
    if (value is Map) {
      final keys = value.keys.cast<String>().toList()..sort();
      return <String, Object?>{
        for (final key in keys) key: _canonical(value[key]),
      };
    }
    if (value is List) return value.map(_canonical).toList(growable: false);
    return value;
  }

  // Canonicalize once for the private snapshot, then stream UTF-8 directly
  // into SHA-256 while counting the exact cache byte budget.
  static (String, int) _fingerprintCanonical(Object? value) {
    final digest = _DigestResult();
    final bytes = _CountingDigestSink(sha256.startChunkedConversion(digest));
    final encoder = JsonUtf8Encoder(
      null,
      null,
      _fingerprintBufferBytes,
    ).startChunkedConversion(bytes);
    encoder.add(value);
    encoder.close();
    return (digest.value!.toString(), bytes.length);
  }

  static String fingerprint(Map<String, Object?> value) =>
      _fingerprintCanonical(_canonical(value)).$1;

  // Reused rows must never expose the previous private snapshot to a decoder.
  // Preserve the mutable wire-value contract without a JSON round trip.
  static Object? _copyJson(Object? value) {
    if (value is Map) {
      return <String, Object?>{
        for (final entry in value.entries)
          entry.key as String: _copyJson(entry.value),
      };
    }
    if (value is List) return value.map(_copyJson).toList(growable: true);
    return value;
  }

  Future<T> read<T>(
    String kind,
    String workspace,
    Future<Map<String, Object?>> Function(Map<String, Object?> payload) request,
    T Function(Map<String, Object?> value) decode,
  ) async {
    final key = (kind, workspace);
    final at = _now();
    _entries.removeWhere((_, entry) => at.difference(entry.at) > _maxAge);
    final previous = _entries.remove(key);
    if (previous != null) _entries[key] = previous;
    final generation = Object();
    _pending.remove(key);
    _pending[key] = generation;
    while (_pending.length > _maxEntries) {
      _pending.remove(_pending.keys.first);
    }
    try {
      final response = await request({
        'workspaceId': workspace,
        'listDeltaV1': true,
        if (previous != null) 'knownListSnapshot': previous.token,
      });
      final value = Map<String, Object?>.of(response);
      final token = value.remove('listSnapshot');
      final edits = value.remove('listDelta');
      if (value['workspaceId'] != workspace ||
          value['projectId'] is! String ||
          (value['projectId'] as String).isEmpty ||
          value['instanceId'] is! String ||
          (value['instanceId'] as String).isEmpty) {
        throw StateError('Git list workspace identity changed.');
      }
      if (edits != null) {
        if (previous == null ||
            edits is! Map ||
            edits['base'] != previous.token ||
            token is! String ||
            value.containsKey('items') ||
            value.containsKey('remoteItems') ||
            value['instanceId'] != previous.value['instanceId'] ||
            value['projectId'] != previous.value['projectId']) {
          throw StateError('Git list delta base changed.');
        }
        final keys = kind == 'branches' ? ['items', 'remoteItems'] : ['items'];
        if (edits.length != keys.length + 1 || !keys.every(edits.containsKey)) {
          throw StateError('Incomplete Git list delta.');
        }
        for (final field in keys) {
          value[field] = _rebuild(
            previous.value[field],
            edits[field],
            kind == 'branches' ? 512 : 200,
          );
        }
      }
      _validate(value, kind);
      _Snapshot? verified;
      if (token != null) {
        if (token is! String || !_snapshotPattern.hasMatch(token)) {
          throw StateError('Git list snapshot fingerprint mismatch.');
        }
        // Detach the verified data before invoking any caller code. Only
        // the latest successful decode may publish the private snapshot.
        final copy = _canonical(value) as Map<String, Object?>;
        final (digest, bytes) = _fingerprintCanonical(copy);
        if (digest != token) {
          throw StateError('Git list snapshot fingerprint mismatch.');
        }
        if (bytes <= _maxBytes) {
          verified = _Snapshot(token, copy, bytes, _now());
        }
      }
      final decoded = decode(value);
      if (identical(_pending[key], generation)) {
        _entries.remove(key);
        if (verified != null) {
          _entries[key] = verified;
          while (_entries.length > _maxEntries ||
              _entries.values.fold<int>(0, (sum, e) => sum + e.bytes) >
                  _maxBytes) {
            _entries.remove(_entries.keys.first);
          }
        }
      }
      return decoded;
    } on Object {
      // On a bad delta, the next refresh is a full read, never an unsafe retry
      // of an uncertain write. Other concurrent reads retain their own result.
      if (identical(_pending[key], generation)) _entries.remove(key);
      rethrow;
    } finally {
      if (identical(_pending[key], generation)) _pending.remove(key);
    }
  }

  static List<Object?> _rebuild(Object? previous, Object? edits, int limit) {
    if (previous is! List || edits is! List || edits.length > limit) {
      throw StateError('Invalid Git list delta rows.');
    }
    final output = <Object?>[];
    final used = <int>{};
    for (final edit in edits) {
      if (edit is Map) {
        output.add(edit);
      } else if (edit is List &&
          edit.length == 2 &&
          edit[0] is int &&
          edit[1] is int) {
        final start = edit[0] as int;
        final length = edit[1] as int;
        if (start < 0 ||
            length < 1 ||
            start > previous.length ||
            length > previous.length - start ||
            output.length + length > limit) {
          throw StateError('Invalid Git list reuse range.');
        }
        for (var i = start; i < start + length; i++) {
          if (!used.add(i)) throw StateError('Duplicate Git list reuse index.');
          output.add(_copyJson(previous[i]));
        }
      } else {
        throw StateError('Invalid Git list delta edit.');
      }
      if (output.length > limit) throw StateError('Git list limit exceeded.');
    }
    return output;
  }

  static void _validate(Map<String, Object?> value, String kind) {
    final status = kind == 'status';
    if (value['truncated'] is! bool ||
        (status &&
            (value['detachedHead'] is! bool ||
                value['checkoutSupported'] is! bool)) ||
        (!status &&
            (value['remoteTruncated'] is! bool ||
                value['remoteActions'] is! bool))) {
      throw StateError('Invalid Git list metadata.');
    }
    for (final field in status ? ['items'] : ['items', 'remoteItems']) {
      final rows = value[field];
      final names = <String>{};
      final nameKey = status ? 'relativePath' : 'name';
      if (rows is! List || rows.length > (status ? 200 : 512)) {
        throw StateError('Invalid Git list size.');
      }
      for (final row in rows) {
        if (row is! Map ||
            row[nameKey] is! String ||
            (row[nameKey] as String).isEmpty ||
            !names.add(row[nameKey] as String) ||
            (status &&
                (!const {
                      'conflict',
                      'deleted',
                      'added',
                      'renamed',
                      'modified',
                    }.contains(row['status']) ||
                    row['staged'] is! bool ||
                    row['unstaged'] is! bool ||
                    row['untracked'] is! bool))) {
          throw StateError('Invalid Git list row.');
        }
      }
    }
  }
}

class _Snapshot {
  const _Snapshot(this.token, this.value, this.bytes, this.at);
  final String token;
  final Map<String, Object?> value;
  final int bytes;
  final DateTime at;
}

class _DigestResult implements Sink<Digest> {
  Digest? value;

  @override
  void add(Digest data) => value = data;

  @override
  void close() {}
}

class _CountingDigestSink implements Sink<List<int>> {
  _CountingDigestSink(this._sink);
  final Sink<List<int>> _sink;
  int length = 0;

  @override
  void add(List<int> data) {
    length += data.length;
    _sink.add(data);
  }

  @override
  void close() => _sink.close();
}
