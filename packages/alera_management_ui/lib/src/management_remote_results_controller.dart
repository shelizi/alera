import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/foundation.dart';

import 'management_room_changes_card.dart' show managementChangeDetail;

/// The files of one piece of work on another computer while they are looked at.
class ManagementRemoteResultsController extends ChangeNotifier {
  ManagementRemoteResultsController({
    required this.client,
    required this.assignmentId,
    this.every = const Duration(seconds: 1),
  });
  final ManagementAgentClient client;
  final String assignmentId;

  /// How often a running copy is asked about.
  final Duration every;

  ManagementRemoteResults? results;
  Object? failed;
  bool loading = false;

  final open = <String>{};
  final diffs = <String, ManagementToolDetail>{};
  final diffFailures = <String, Object>{};
  final failures = <String, Object>{};

  /// Received of the size, while the content is read for a preview.
  final reading = <String, double>{};
  final _copies = <String, ManagementRemoteCopy>{};
  Timer? _timer;
  int _generation = 0;
  bool _gone = false;

  ManagementRemoteCopy copyOf(ManagementRemoteFileEntry file) =>
      _copies[file.id] ?? file.copy;

  void _changed() {
    if (!_gone) notifyListeners();
  }

  /// Also the way to see a file as it is now, which has another ID then.
  Future<void> load() async {
    final generation = ++_generation;
    loading = true;
    failed = null;
    _changed();
    try {
      final found = await client.remoteResults(assignmentId);
      if (generation != _generation || _gone) return;
      results = found;
      open.clear();
      diffs.clear();
      diffFailures.clear();
      failures.clear();
      _copies.clear();
      _watch();
    } on Object catch (error) {
      if (generation != _generation) return;
      failed = error;
    }
    loading = false;
    _changed();
  }

  Future<void> toggle(ManagementRemoteFileEntry file) async {
    if (!open.remove(file.id)) {
      open.add(file.id);
      if (!diffs.containsKey(file.id)) await loadDiff(file);
    }
    _changed();
  }

  Future<void> loadDiff(ManagementRemoteFileEntry file) async {
    diffFailures.remove(file.id);
    _changed();
    try {
      final found = await client.remoteResultDiff(assignmentId, file.id);
      diffs[file.id] = managementChangeDetail(
        ManagementFileChange(file.path, file.added, file.removed),
        found.patch,
        found.truncated,
      );
    } on Object catch (error) {
      diffFailures[file.id] = error;
    }
    _changed();
  }

  Future<void> fetch(ManagementRemoteFileEntry file) async {
    failures.remove(file.id);
    _copies[file.id] = ManagementRemoteCopy(
      state: ManagementRemoteCopyState.fetching,
      size: file.size,
    );
    _changed();
    try {
      _copies[file.id] = await client.fetchRemoteResult(assignmentId, file.id);
    } on Object catch (error) {
      _copies.remove(file.id);
      failures[file.id] = error;
    }
    _watch();
    _changed();
  }

  Iterable<ManagementRemoteFileEntry> get _fetching =>
      (results?.files ?? const <ManagementRemoteFileEntry>[]).where(
        (file) => copyOf(file).state == ManagementRemoteCopyState.fetching,
      );

  void _watch() {
    if (_gone || _timer != null || _fetching.isEmpty) return;
    _timer = Timer(every, () async {
      for (final file in _fetching.toList()) {
        try {
          final copy = await client.fetchRemoteResult(
            assignmentId,
            file.id,
            start: false,
          );
          _copies[file.id] = copy;
        } on Object {
          // The Host goes on by itself, and is asked again.
        }
      }
      _timer = null;
      _watch();
      _changed();
    });
  }

  /// The content of a copy, or null when it could not be read.
  Future<Uint8List?> read(ManagementRemoteFileEntry file) async {
    failures.remove(file.id);
    reading[file.id] = 0;
    _changed();
    try {
      return await client.readRemoteResult(
        assignmentId,
        file.id,
        onProgress: (received, size) {
          reading[file.id] = size > 0 ? received / size : 0;
          _changed();
        },
      );
    } on Object catch (error) {
      failures[file.id] = error;
      return null;
    } finally {
      reading.remove(file.id);
      _changed();
    }
  }

  @override
  void dispose() {
    _gone = true;
    _timer?.cancel();
    super.dispose();
  }
}
