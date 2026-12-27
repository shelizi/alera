import 'package:alera_mobile/remote_client.dart';

/// Branches of the workspace. The Host refuses anything that would overwrite
/// local changes or that no longer matches what the user was shown.
class const WorkspaceBranchActions({
  required final MobileRuntimeClient client,
  required final String workspaceId,
}) {
  Future<MobileLocalBranchCatalog> load() async {
    try {
      return await client.loadWorkspaceGitBranches(workspaceId);
    } on MobileGitBranchManagementState {
      throw StateError(
        'Branches cannot be changed now. Finish the merge or rebase in this '
        'workspace, or check out a branch, and try again.',
      );
    }
  }

  Future<void> switchTo(String branch) async {
    final workspaces = await client.listWorkspaces();
    final workspace = workspaces.firstWhere(
      (workspace) => workspace.id == workspaceId,
      orElse: () => throw StateError('This workspace no longer exists.'),
    );
    await _explained(() => client.switchWorkspaceBranch(workspace, branch));
  }

  /// Creates [name] where [source] is, and switches to it.
  Future<void> create(
    MobileLocalBranchCatalog catalog,
    MobileLocalBranch source,
    String name,
  ) async {
    await client.mutateWorkspaceGitBranch(
      catalog,
      .create,
      source,
      newBranch: name,
    );
    await switchTo(name);
  }

  Future<void> rename(
    MobileLocalBranchCatalog catalog,
    MobileLocalBranch branch,
    String name,
  ) => client.mutateWorkspaceGitBranch(
    catalog,
    .rename,
    branch,
    newBranch: name,
  );

  Future<void> delete(
    MobileLocalBranchCatalog catalog,
    MobileLocalBranch branch,
  ) => client.mutateWorkspaceGitBranch(catalog, .delete, branch);

  /// Pulls or pushes [branch], which may be open in another workspace.
  Future<void> transfer(
    MobileLocalBranchCatalog catalog,
    MobileLocalBranch branch,
    MobileGitBranchRemoteAction action,
  ) async => client.applyWorkspaceGitBranchRemote(
    catalog,
    branch,
    action,
    await client.reviewWorkspaceGitBranchRemote(catalog, branch, action),
  );

  /// Creates the local branch of [remote], tracks it and switches to it.
  Future<void> checkOut(
    MobileLocalBranchCatalog catalog,
    MobileLocalBranch remote,
  ) async {
    final review = await client.reviewWorkspaceGitRemoteCheckout(
      catalog,
      remote,
    );
    await _explained(
      () => client.checkoutWorkspaceGitRemoteBranch(catalog, remote, review),
    );
  }

  /// The Host only says that Git refused, which is nearly always for this.
  Future<void> _explained(Future<void> Function() checkout) async {
    try {
      await checkout();
    } on StateError catch (error) {
      if (!error.message.contains('git checkout failed')) rethrow;
      throw StateError(
        'Git could not switch branches. If the other branch would overwrite '
        'your changes, commit or discard them first.',
      );
    }
  }
}

/// Why [name] cannot be a new branch, or null when it can.
String? invalidBranchName(MobileLocalBranchCatalog catalog, String name) =>
    !validMobileLocalBranchName(name)
    ? 'This name cannot be used for a branch.'
    : catalog.find(name) != null
    ? 'A branch with this name already exists.'
    : null;
