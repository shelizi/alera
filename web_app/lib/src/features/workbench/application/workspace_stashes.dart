import 'package:alera_mobile/remote_client.dart';

/// Stashed changes of one workspace. Every change names the stash and the
/// branch the user was shown, and the Host refuses when either has moved on.
class const WorkspaceStashes({
  required final MobileRuntimeClient client,
  required final String workspaceId,
}) {
  Future<MobileGitStashState> load() =>
      client.loadWorkspaceGitStashes(workspaceId);

  /// Stashes changes to tracked files. New files stay where they are.
  Future<void> save(MobileGitStashState shown, String message) =>
      client.saveWorkspaceGitStash(shown, message);

  Future<void> apply(MobileGitStashState shown, MobileGitStashItem item) =>
      client.applyWorkspaceGitStash(shown, item.oid);

  Future<void> drop(MobileGitStashState shown, MobileGitStashItem item) =>
      client.dropWorkspaceGitStash(shown, item.oid);

  Future<void> pop(MobileGitStashState shown, MobileGitStashItem item) async {
    final result = await client.popWorkspaceGitStash(shown, item.oid);
    if (!result.dropConfirmed) {
      throw StateError(
        'The changes were applied, but the stash could not be removed.',
      );
    }
  }

  /// Its staged and then its unstaged changes.
  Future<({String patch, bool truncated})> preview(
    MobileGitStashItem item,
  ) async {
    final preview = await client.previewWorkspaceGitStash(
      workspaceId,
      item.oid,
    );
    return (
      patch: [
        preview.stagedPatch,
        preview.unstagedPatch,
      ].where((patch) => patch.isNotEmpty).join('\n'),
      truncated: preview.stagedTruncated || preview.unstagedTruncated,
    );
  }
}
