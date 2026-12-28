part of 'workspace_service.dart';

extension WorkspaceServiceRemoval on WorkspaceService {
  Future<void> removeWorkspace({
    required Project project,
    required Workspace workspace,
    String? activeWorkspaceId,
    bool allowExternalWorktreeRemoval = false,
    WorkspaceBranchRemoval? branchRemoval,
  }) async {
    if (workspace.isMain) {
      throw WorkspaceException('The main workspace cannot be removed');
    }
    final managedRuntime = _managedRuntime;
    if (managedRuntime != null) {
      await managedRuntime.removeWorkspace(
        workspace: workspace,
        activeWorkspaceId: activeWorkspaceId,
        allowExternalWorktreeRemoval: allowExternalWorktreeRemoval,
        branchRemoval: branchRemoval,
      );
      return;
    }
    if (!await _filesystemEntryIsMissing(workspace.path)) {
      final status = await _gitBackend.status(workspace.path);
      final unsaved = {for (final entry in status.entries) entry.path};
      if (unsaved.isNotEmpty) {
        throw WorkspaceException(
          'Worktree has uncommitted or untracked files '
          '(${unsaved.length}). '
          'Commit or discard them, then remove it again.',
        );
      }
    }
    try {
      await _gitBackend.removeWorktree(
        repoPath: project.repoPath,
        path: workspace.path,
        force: true,
      );
    } on WorktreeNotFoundException catch (error) {
      if (!await _filesystemEntryIsMissing(workspace.path)) {
        throw WorkspaceException(
          'git worktree remove failed',
          stderr: error.context,
        );
      }
    } on GitException catch (error) {
      throw WorkspaceException(
        'git worktree remove failed',
        stderr: error.context,
      );
    }
    await _repository.removeWorkspace(workspace.id, cascadeTabs: true);
  }

  Future<bool> _filesystemEntryIsMissing(String path) async {
    try {
      return await FileSystemEntity.type(path, followLinks: false) ==
          FileSystemEntityType.notFound;
    } on FileSystemException catch (error) {
      throw WorkspaceException(
        'Could not inspect workspace path',
        stderr: error.message,
      );
    }
  }
}
