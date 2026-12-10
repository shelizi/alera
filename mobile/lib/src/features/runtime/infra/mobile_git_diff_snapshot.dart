import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:crypto/crypto.dart';

const mobileGitDiffSnapshotCapability = 'mobileWorkspaceGitDiffSnapshotV1';
const mobileGitDiffDeltaCapability = 'mobileWorkspaceGitDiffDeltaV1';

const _maxDeltaBytes = 512 * 1024;
const _maxDeltaLines = 16384;
const _maxDeltaEdits = 256;

/// Unlike LineSplitter, keep every LF, CR and final unterminated line.
List<String> _exactLines(String patch) {
  final lines = <String>[];
  var start = 0;
  while (start < patch.length) {
    final end = patch.indexOf('\n', start);
    final next = end == -1 ? patch.length : end + 1;
    lines.add(patch.substring(start, next));
    if (lines.length > _maxDeltaLines) {
      throw StateError('Git patch delta exceeds line limit.');
    }
    start = next;
  }
  return lines;
}

String _reconstructPatch(String previous, Object? edits) {
  Never invalid() => throw StateError('Invalid Git patch delta.');
  if (previous.length > _maxDeltaBytes ||
      utf8.encode(previous).length > _maxDeltaBytes ||
      edits is! List ||
      edits.isEmpty ||
      edits.length > _maxDeltaEdits) {
    invalid();
  }
  final lines = _exactLines(previous);
  final result = StringBuffer();
  var units = 0;
  var reused = false;
  void append(String text) {
    units += text.length;
    if (units > _maxDeltaBytes) invalid();
    result.write(text);
  }

  for (final edit in edits) {
    if (edit is String && edit.isNotEmpty) {
      append(edit);
    } else if (edit is List &&
        edit.length == 2 &&
        edit[0] is int &&
        edit[1] is int) {
      final start = edit[0] as int;
      final count = edit[1] as int;
      if (start < 0 ||
          count < 1 ||
          start >= lines.length ||
          count > lines.length - start) {
        invalid();
      }
      reused = true;
      for (var i = start; i < start + count; i++) {
        append(lines[i]);
      }
    } else {
      invalid();
    }
  }
  if (!reused) invalid();
  final patch = result.toString();
  if (utf8.encode(patch).length > _maxDeltaBytes) invalid();
  _exactLines(patch);
  return patch;
}

typedef _Key = (String, String, String?, bool);

/// Connection-local presentation cache. Every read still requests a freshly
/// generated patch from the Host, and only exact matching receipts reuse it.
class MobileGitDiffSnapshotCache {
  MobileGitDiffSnapshotCache({DateTime Function()? now})
    : _now = now ?? DateTime.now;
  final DateTime Function() _now;
  static const _maxEntries = 8;
  static const _maxBytes = 1024 * 1024;
  static const _maxAge = Duration(minutes: 5);
  static final _hash = RegExp(r'^[0-9a-f]{64}$');
  final _entries = <_Key, _Entry>{};
  final _pending = <_Key, Object>{};

  Future<MobileWorkspaceFileDiff> read({
    required String workspaceId,
    required String relativePath,
    required String? area,
    required bool fullContext,
    bool enableDelta = false,
    required Future<Map<String, Object?>> Function(Map<String, Object?>)
    request,
  }) async {
    final key = (workspaceId, relativePath, area, fullContext);
    final now = _now();
    _entries.removeWhere((_, entry) => now.difference(entry.at) >= _maxAge);
    final previous = _entries.remove(key);
    if (previous != null) _entries[key] = previous;
    final generation = Object();
    _pending.remove(key);
    _pending[key] = generation;
    while (_pending.length > _maxEntries) {
      _pending.remove(_pending.keys.first);
    }
    Never invalid() =>
        throw StateError('Host did not confirm the exact Git patch snapshot.');
    bool validHash(Object? value) => value is String && _hash.hasMatch(value);
    bool validIdentity(Object? value) => value is String && value.isNotEmpty;
    try {
      final reply = await request({
        'workspaceId': workspaceId,
        'relativePath': relativePath,
        'area': ?area,
        if (fullContext) 'fullContext': true,
        'diffSnapshotV1': true,
        if (enableDelta) 'diffDeltaV1': true,
        if (previous != null) 'knownPatchSnapshot': previous.token,
      });
      final token = reply['patchSnapshot'];
      final digest = reply['patchSha256'];
      final project = reply['projectId'];
      final instance = reply['instanceId'];
      final truncated = reply['truncated'];
      final unchanged = reply['patchUnchanged'];
      final delta = reply['patchDelta'];
      if (reply['workspaceId'] != workspaceId ||
          reply['relativePath'] != relativePath ||
          reply['area'] != area ||
          reply['fullContext'] != fullContext ||
          truncated is! bool ||
          !validIdentity(project) ||
          !validIdentity(instance) ||
          !validHash(token) ||
          !validHash(digest) ||
          (unchanged != null && unchanged is! bool)) {
        invalid();
      }
      late MobileWorkspaceFileDiff result;
      if (unchanged == true) {
        if (previous == null ||
            reply.containsKey('patch') ||
            reply.containsKey('patchDelta') ||
            token != previous.token ||
            digest != previous.digest ||
            instance != previous.instance ||
            project != previous.project ||
            truncated != previous.value.truncated) {
          invalid();
        }
        result = previous.value;
      } else {
        final String patch;
        if (reply.containsKey('patchDelta')) {
          if (!enableDelta ||
              previous == null ||
              delta is! Map ||
              delta.length != 2 ||
              delta['base'] != previous.token ||
              token == previous.token ||
              instance != previous.instance ||
              project != previous.project ||
              reply.containsKey('patch')) {
            invalid();
          }
          patch = _reconstructPatch(previous.value.patch, delta['edits']);
        } else {
          final full = reply['patch'];
          if (full is! String) invalid();
          patch = full;
        }
        if (sha256.convert(utf8.encode(patch)).toString() != digest) {
          invalid();
        }
        result = MobileWorkspaceFileDiff(
          relativePath: relativePath,
          patch: patch,
          truncated: truncated,
          fullContext: fullContext,
          area: area,
        );
      }
      if (identical(_pending[key], generation)) {
        _entries.remove(key);
        final cost =
            2 *
                (result.patch.length +
                    workspaceId.length +
                    relativePath.length +
                    (area?.length ?? 0) +
                    (project as String).length +
                    (instance as String).length +
                    128) +
            256;
        if (cost <= _maxBytes) {
          _entries[key] = _Entry(
            token as String,
            digest as String,
            project,
            instance,
            result,
            cost,
            _now(),
          );
          while (_entries.length > _maxEntries ||
              _entries.values.fold<int>(0, (sum, entry) => sum + entry.cost) >
                  _maxBytes) {
            _entries.remove(_entries.keys.first);
          }
        }
      }
      return result;
    } on Object {
      if (identical(_pending[key], generation)) _entries.remove(key);
      rethrow;
    } finally {
      if (identical(_pending[key], generation)) _pending.remove(key);
    }
  }

  void clear() {
    _entries.clear();
    _pending.clear();
  }
}

class _Entry {
  const _Entry(
    this.token,
    this.digest,
    this.project,
    this.instance,
    this.value,
    this.cost,
    this.at,
  );
  final String token;
  final String digest;
  final String project;
  final String instance;
  final MobileWorkspaceFileDiff value;
  final int cost;
  final DateTime at;
}
