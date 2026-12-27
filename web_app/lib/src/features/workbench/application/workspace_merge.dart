import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'workspace_merge.g.dart';

/// Whether a merge waits to be finished here, and what it is stuck on. Null
/// when the Host cannot merge.
@Riverpod(retry: neverRetry)
Future<MobileGitIntegrationSnapshot?> workspaceMergeState(
  Ref ref,
  String runtimeId,
  String workspaceId,
) async {
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  return client.supportsWorkspaceGitIntegrate
      ? (await client.loadWorkspaceGitIntegration(workspaceId)).snapshot
      : null;
}

/// Merges and rebases the current branch of one workspace.
class const WorkspaceMerge({
  required final MobileRuntimeClient client,
  required final String workspaceId,
}) {
  /// Returns what the user should know, or null when it went through.
  Future<String?> merge(MobileLocalBranch branch) => _integrate(.merge, branch);

  Future<String?> rebaseOnto(MobileLocalBranch branch) =>
      _integrate(.rebase, branch);

  Future<String?> _integrate(
    MobileGitIntegrationAction action,
    MobileLocalBranch branch,
  ) async {
    final state = await client.loadWorkspaceGitIntegration(workspaceId);
    if (!state.snapshot.clean) {
      throw StateError(
        state.snapshot.merging
            ? 'Finish or abort the merge in this workspace first.'
            : 'Commit, stash or discard the changes in this workspace first.',
      );
    }
    return _finished(
      await client.integrateWorkspaceGit(
        state,
        action,
        MobileGitIntegrationTarget(
          action: action,
          oid: branch.oid,
          label: branch.name,
          branchName: branch.name,
          remote: branch.remote,
        ).payload(),
      ),
    );
  }

  /// Applies, reverts or resets to [commit]. A merge commit is compared with
  /// its first parent.
  Future<String?> replay(
    MobileGitIntegrationAction action,
    MobileWorkspaceGitCommit commit, {
    MobileGitResetMode? resetMode,
  }) async => _finished(
    await client.integrateWorkspaceGit(
      await client.loadWorkspaceGitIntegration(workspaceId),
      action,
      MobileGitIntegrationTarget(
        action: action,
        oid: commit.id,
        label: commit.summary,
        parents: commit.parents,
      ).payload(
        mainline:
            commit.parents.length > 1 &&
                (action == .cherryPick || action == .revert)
            ? 1
            : null,
        resetMode: resetMode,
      ),
    ),
  );

  /// Creates a branch or a tag called [name] at [commit].
  Future<void> name(
    MobileGitIntegrationAction action,
    MobileWorkspaceGitCommit commit,
    String name,
  ) async => _finished(
    await client.integrateWorkspaceGit(
      await client.loadWorkspaceGitIntegration(workspaceId),
      action,
      {'targetOid': commit.id, 'name': name},
    ),
  );

  String? _finished(MobileGitIntegrationState result) {
    return switch (result.outcome) {
      'completed' => null,
      'conflict' =>
        'The merge has conflicts. Resolve them, stage the files, '
            'and finish the merge.',
      'aborted' =>
        'There were conflicts, so nothing was changed. '
            'Use a terminal to resolve them.',
      _ => throw StateError('The Host could not confirm the result.'),
    };
  }

  Future<void> finish() async {
    final state = await client.loadWorkspaceGitIntegration(workspaceId);
    if (!state.snapshot.canFinish) {
      throw StateError('Resolve all conflicts and stage the files first.');
    }
    await client.integrateWorkspaceGit(state, .finishMerge, const {});
  }

  Future<void> abort() async => client.integrateWorkspaceGit(
    await client.loadWorkspaceGitIntegration(workspaceId),
    .abortMerge,
    const {},
  );
}
