import 'dart:convert';
import 'dart:typed_data';

import 'management_agent_client.dart';

/// How far the copy of a file on the computer of the Host is.
enum ManagementRemoteCopyState { none, fetching, ready, failed }

class ManagementRemoteCopy {
  const ManagementRemoteCopy({
    this.state = ManagementRemoteCopyState.none,
    this.received = 0,
    this.size = 0,
    this.name,
    this.path,
    this.problem,
    this.runnable = false,
  });

  static ManagementRemoteCopy fromJson(Object? json) {
    if (json is! Map) return const ManagementRemoteCopy();
    return ManagementRemoteCopy(
      state:
          ManagementRemoteCopyState.values.asNameMap()[json['state']] ??
          ManagementRemoteCopyState.none,
      received: json['receivedBytes'] as int? ?? 0,
      size: json['size'] as int? ?? 0,
      name: json['name'] as String?,
      path: json['path'] as String?,
      problem: json['problem'] as String?,
      runnable: json['runnable'] == true,
    );
  }

  final ManagementRemoteCopyState state;
  final int received;
  final int size;
  final String? name;

  /// On the computer of the Host. Phones are never told.
  final String? path;

  /// A code of the Host, or a sentence of an older one.
  final String? problem;

  /// Opening it can run it.
  final bool runnable;
}

/// A file that work on another computer changed or named.
class ManagementRemoteFileEntry {
  const ManagementRemoteFileEntry({
    required this.id,
    required this.name,
    required this.path,
    this.changed = false,
    this.size = 0,
    this.added = 0,
    this.removed = 0,
    this.diff = false,
    this.problem,
    this.runnable = false,
    this.copy = const ManagementRemoteCopy(),
  });

  static ManagementRemoteFileEntry? fromJson(Object? json) => switch (json) {
    {'id': final String id, 'name': final String name} =>
      ManagementRemoteFileEntry(
        id: id,
        name: name,
        path: json['path'] as String? ?? name,
        changed: json['from'] == 'changed',
        size: json['size'] as int? ?? 0,
        added: json['added'] as int? ?? 0,
        removed: json['removed'] as int? ?? 0,
        diff: json['diff'] == true,
        problem: json['problem'] as String?,
        runnable: json['runnable'] == true,
        copy: ManagementRemoteCopy.fromJson(json['local']),
      ),
    _ => null,
  };

  final String id;
  final String name;
  final String path;
  final bool changed;
  final int size;
  final int added;
  final int removed;

  /// Whether its difference can be asked for.
  final bool diff;

  /// Why the file is not sent.
  final String? problem;
  final bool runnable;
  final ManagementRemoteCopy copy;
}

typedef ManagementRemoteResults = ({
  List<ManagementRemoteFileEntry> files,
  int more,
  bool shared,
});

/// Requests about work on another computer, for a Host whose room names the
/// feature `remoteResults`.
extension ManagementRemoteResultRequests on ManagementAgentClient {
  /// The other computer is connected to and reads its worktree first.
  static const _asking = Duration(seconds: 100);

  Future<ManagementRemoteResults> remoteResults(String assignmentId) async {
    final json = await request('remoteResults', {
      'assignmentId': assignmentId,
    }, _asking);
    return (
      files: [
        for (final item in managementItems(json['files']))
          ?ManagementRemoteFileEntry.fromJson(item),
      ],
      more: json['more'] as int? ?? 0,
      shared: json['shared'] == true,
    );
  }

  Future<({String patch, bool truncated})> remoteResultDiff(
    String assignmentId,
    String resultId,
  ) async {
    final json = await request('remoteResultDiff', {
      'assignmentId': assignmentId,
      'resultId': resultId,
    }, _asking);
    return (
      patch: json['diff'] as String? ?? '',
      truncated: json['truncated'] == true,
    );
  }

  /// Starts copying the file to the computer of the Host and answers at once.
  /// Without [start] it only says how far it is.
  Future<ManagementRemoteCopy> fetchRemoteResult(
    String assignmentId,
    String resultId, {
    bool start = true,
  }) async => ManagementRemoteCopy.fromJson(
    await request('fetchRemoteResult', {
      'assignmentId': assignmentId,
      'resultId': resultId,
      'start': start,
    }),
  );

  /// The whole copy, in the parts the Host gives.
  Future<Uint8List> readRemoteResult(
    String assignmentId,
    String resultId, {
    void Function(int received, int size)? onProgress,
  }) async {
    final content = BytesBuilder(copy: false);
    while (true) {
      final json = await request('readRemoteResult', {
        'assignmentId': assignmentId,
        'resultId': resultId,
        'offset': content.length,
      }, _asking);
      final size = json['size'] as int? ?? 0;
      final part = base64Decode(json['data'] as String? ?? '');
      // An answer that brings nothing would be asked for forever.
      if (part.isEmpty || content.length + part.length > size) {
        throw const FormatException('Invalid file part');
      }
      content.add(part);
      onProgress?.call(content.length, size);
      if (content.length == size) return content.takeBytes();
    }
  }
}
