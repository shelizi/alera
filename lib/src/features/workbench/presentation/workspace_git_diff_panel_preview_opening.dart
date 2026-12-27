part of 'workspace_git_diff_panel.dart';

extension on _WorkspaceGitDiffPanelState {
  Future<void> _openGitDiff({
    String? relativePath,
    GitChangeArea? area,
    String? gitDiffRoot,
    required WorkspaceGitDiffScope scope,
    bool preview = false,
  }) {
    assert(
      gitDiffRoot == null ||
          gitDiffRoot == widget.sourceControlScope.relativeRoot,
    );
    final beside = isOpenBesideModifierPressed(Theme.of(context).platform)
        ? widget.onOpenGitDiffBeside
        : null;
    return _previewOpening.openWorkingTree(
      onOpen: beside ?? widget.onOpenGitDiff,
      singleOpen: beside != null,
      relativePath: widget.sourceControlScope.toWorkspaceRelativePath(
        relativePath,
      ),
      area: area,
      gitDiffRoot: widget.sourceControlScope.relativeRoot,
      scope: scope,
      preview: preview,
    );
  }

  Future<void> _openCommitFile(
    GitHistoryItem item,
    GitCommitChangeEntry entry,
  ) async {
    final beside = isOpenBesideModifierPressed(Theme.of(context).platform)
        ? widget.onOpenGitCommitDiffBeside
        : null;
    final onOpen = beside ?? widget.onOpenGitCommitDiff;
    final sourceScope = widget.sourceControlScope;
    final workspaceId = widget.workspace.id;
    try {
      final compare = await _commitCompareFor(item);
      if (!mounted ||
          widget.workspace.id != workspaceId ||
          widget.sourceControlScope.path != sourceScope.path) {
        return;
      }
      await _previewOpening.openCommitFile(
        onOpen: onOpen,
        singleOpen: beside != null,
        relativePath: widget.sourceControlScope.toWorkspaceRelativePath(
          entry.path,
        ),
        oldPath: widget.sourceControlScope.toWorkspaceRelativePath(
          entry.oldPath,
        ),
        gitDiffRoot: widget.sourceControlScope.relativeRoot,
        commitOid: compare.summary.commitOid,
        parentOid: compare.summary.parentOid,
        compareRef: compare.summary.compareRef,
        subject: item.subject,
        message: item.message,
        keepKey: 'commit:${item.id}:${entry.path}',
      );
    } catch (error) {
      if (mounted) {
        AleraToast.show(context, message: _messageFor(error), tone: .error);
      }
    }
  }
}

final class _GitDiffPreviewOpening(final DateTime Function() _now) {
  String? _lastKey;
  DateTime? _lastAt;

  void reset() {
    _lastKey = null;
    _lastAt = null;
  }

  bool shouldKeep(String key) {
    final now = _now();
    if (_lastKey == key &&
        _lastAt != null &&
        now.difference(_lastAt!) <= kDoubleTapTimeout) {
      _lastKey = null;
      _lastAt = null;
      return true;
    }
    _lastKey = key;
    _lastAt = now;
    return false;
  }

  Future<void> openWorkingTree({
    required OpenGitDiffTabCallback onOpen,
    required String? relativePath,
    GitChangeArea? area,
    required String? gitDiffRoot,
    required WorkspaceGitDiffScope scope,
    required bool preview,
    bool singleOpen = false,
  }) {
    Future<void> open({required bool preview}) {
      return onOpen(
        relativePath: relativePath,
        area: area,
        gitDiffRoot: gitDiffRoot,
        scope: scope,
        preview: preview,
      );
    }

    if (singleOpen) {
      // A second open would recompute the opposite pane after focus changes.
      reset();
      return open(preview: preview);
    }
    if (!preview) {
      return open(preview: false);
    }
    final keep = shouldKeep(
      'working:${scope.key}:${area?.key ?? ''}:${relativePath ?? ''}',
    );
    if (!keep) {
      return open(preview: true);
    }
    return open(preview: true).whenComplete(() => open(preview: false));
  }

  Future<void> openCommitFile({
    required OpenGitCommitDiffTabCallback onOpen,
    required String? relativePath,
    required String? oldPath,
    required String? gitDiffRoot,
    required String commitOid,
    required String? parentOid,
    required String compareRef,
    required String? subject,
    required String? message,
    required String keepKey,
    bool singleOpen = false,
  }) async {
    Future<void> open({required bool preview}) {
      return onOpen(
        relativePath: relativePath,
        oldPath: oldPath,
        scope: .file,
        gitDiffRoot: gitDiffRoot,
        commitOid: commitOid,
        parentOid: parentOid,
        compareRef: compareRef,
        subject: subject,
        message: message,
        preview: preview,
      );
    }

    if (singleOpen) {
      reset();
      await open(preview: true);
      return;
    }
    await open(preview: true);
    if (shouldKeep(keepKey)) {
      await open(preview: false);
    }
  }
}
