import 'dart:async';
import 'dart:collection';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/workspace_history.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'committed_changes.g.dart';

typedef FilePatch = ({String path, String patch, bool truncated});

/// The changes read so far, in the order of the files, and how many there are.
typedef PatchList = ({List<FilePatch> files, int total});

/// How many files are asked for at the same time.
const _requests = 4;

/// The changes of all files between two commits, one after the other.
@Riverpod(retry: neverRetry)
Stream<PatchList> committedPatches(
  Ref ref,
  String runtimeId,
  String workspaceId, {
  required String commit,
  required String? baseCommit,
  required bool wholeFile,
}) async* {
  final changed = await ref.watch(
    commitFilesProvider(
      runtimeId,
      workspaceId,
      commit: commit,
      baseCommit: baseCommit,
    ).future,
  );
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  Future<FilePatch> read(MobileWorkspaceGitChangedFile file) async {
    final diff = await client.loadWorkspaceGitBranchRevisionPatch(
      workspaceId: workspaceId,
      baseCommit: baseCommit,
      targetCommit: commit,
      relativePath: file.relativePath,
      fullContext: wholeFile,
    );
    return (
      path: file.relativePath,
      patch: diff.patch,
      truncated: diff.truncated,
    );
  }

  final left = Queue.of(changed.items);
  final asked = Queue<Future<FilePatch>>();
  final files = <FilePatch>[];
  final total = left.length;
  while (left.isNotEmpty || asked.isNotEmpty) {
    while (left.isNotEmpty && asked.length < _requests) {
      asked.add(read(left.removeFirst())..ignore());
    }
    files.add(await asked.removeFirst());
    yield (files: List.unmodifiable(files), total: total);
  }
  if (total == 0) yield (files: const [], total: 0);
}
