import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/version/application/page_work.dart';
import 'package:alera_web/src/app/page_state.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'workspace_git_actions.g.dart';

/// Changes to the Git state of one workspace.
class const WorkspaceGitActions({
  required final MobileRuntimeClient client,
  required final String workspaceId,
}) {
  /// The most files one staging request may name.
  static const _batch = 200;

  Future<void> stage(List<String> paths, {required bool stage}) async {
    if (!client.supportsWorkspaceGitBatch) {
      for (final path in paths) {
        await client.stageWorkspaceFile(
          workspaceId: workspaceId,
          relativePath: path,
          stage: stage,
        );
      }
      return;
    }
    for (var start = 0; start < paths.length; start += _batch) {
      await client.stageWorkspaceFiles(
        workspaceId: workspaceId,
        relativePaths: paths.skip(start).take(_batch).toList(),
        stage: stage,
      );
    }
  }

  /// Stages or unstages one change of a file, or only the line at [line] in it.
  Future<void> stagePart(
    MobileGitPartialStageSelection change, {
    int? line,
  }) async => client.applyPartialStage(
    await client.reviewPartialStage(
      line == null ? change : change.chooseLine(line),
    ),
    confirmed: true,
  );

  /// Commits only if the staged files are still the ones the user was looking
  /// at: an Agent may have staged something in the meantime.
  Future<void> commit(String message, {required Set<String> shown}) async =>
      client.commitWorkspaceGitStaged(await _reviewed(shown), message);

  Future<String> writeMessage({required Set<String> shown}) async =>
      client.generateWorkspaceGitCommitMessage(await _reviewed(shown));

  Future<MobileGitCommitPreview> _reviewed(Set<String> shown) async {
    final preview = await client.loadWorkspaceGitCommitPreview(workspaceId);
    if (preview.stagedFiles != shown.length ||
        !shown.containsAll(preview.paths)) {
      throw StateError('Staged files have changed. Review them and try again.');
    }
    return preview;
  }

  Future<void> discard(String path) async => client.discardWorkspaceGitChanges(
    await client.reviewWorkspaceGitDiscard(workspaceId, path),
  );

  /// Adds the untracked file to `.gitignore`.
  Future<void> ignore(String path) async => client.ignoreWorkspaceGitFile(
    await client.reviewWorkspaceGitIgnore(workspaceId, path),
  );

  /// Discards one file after the other, as each is reviewed by the Host.
  Future<void> discardAll(List<String> paths) => Future.forEach(paths, discard);

  Future<MobileGitSyncState> _syncState() =>
      client.loadWorkspaceGitSyncState(workspaceId);

  /// Pushes what was just committed.
  Future<void> push() async => sync(await _syncState(), .push);

  /// Pulls and then pushes, as far as there is something to.
  Future<void> syncBoth() async {
    var state = await _syncState();
    if ((state.behind ?? 0) > 0) {
      await sync(state, .pull);
      state = await _syncState();
    }
    if ((state.ahead ?? 0) > 0) await sync(state, .push);
  }

  Future<void> sync(
    MobileGitSyncState observed,
    MobileGitSyncAction action,
  ) async {
    final target = syncTarget(observed);
    if (target == null) throw StateError('This repository has no remote.');
    await client.syncWorkspaceGit(
      observed,
      action,
      remote: target.remote,
      remoteBranch: action == .push ? target.branch : null,
    );
  }
}

/// Where the branch is pushed: its upstream, or a branch of the same name.
MobileGitSyncTarget? syncTarget(MobileGitSyncState state) {
  if (state.upstream case final upstream?) return upstream;
  final remotes = state.remotes;
  if (state.branch == null || remotes.isEmpty) return null;
  return MobileGitSyncTarget(
    remote: remotes.contains('origin') ? 'origin' : remotes.first,
    branch: state.branch!,
  );
}

/// The message being written, kept while other workspaces are shown and across
/// a reload.
@Riverpod(keepAlive: true)
class CommitMessage extends _$CommitMessage {
  @override
  String build(String runtimeId, String workspaceId) {
    final store = ref.watch(pageStateStoreProvider);
    final key = 'commit/$runtimeId/$workspaceId';
    listenSelf(
      (_, message) => store.write(key, message.isEmpty ? null : message),
    );
    ref.onDispose(
      ref.read(pageWorkProvider).watch(() => state.isNotEmpty, lost: false),
    );
    return store.restore(key, (message) => message as String) ?? '';
  }

  void write(String message) => state = message;
}
