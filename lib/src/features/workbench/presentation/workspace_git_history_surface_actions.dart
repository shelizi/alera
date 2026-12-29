part of 'workspace_git_history_surface.dart';

extension _WorkspaceGitHistorySurfaceActions
    on _WorkspaceGitHistorySurfaceState {
  Future<void> _openCommitMenu(
    GitHistoryItem item,
    Offset globalPosition,
  ) async {
    final action = await showGitHistoryCommitMenu(
      context,
      item,
      globalPosition,
      currentBranchName: _currentRef?.name,
      readOnly: _reviewing,
    );
    if (!mounted || action == null) {
      return;
    }
    final handled = await runGitHistoryCommitMenuAction(
      context: context,
      action: action,
      item: item,
      backend: ref.read(gitBackendProvider),
      path: _sourceControlScope.path,
      currentBranchName: _currentRef?.name,
      onMutationSuccess: _refreshAfterGitHistoryMutation,
      onCreateWorktree: _createWorktreeFromHistory,
    );
    if (handled || !mounted) {
      return;
    }
    switch (action) {
      case GitHistoryCommitMenuAction.copyHash:
        await _copyCommitText(item.id, 'Commit Hash');
      case GitHistoryCommitMenuAction.copySubject:
        await _copyCommitText(item.subject, 'Commit Subject');
      case GitHistoryCommitMenuAction.checkoutCommit:
        await _checkoutCommit(item);
      case GitHistoryCommitMenuAction.revertCommit:
        await _revertCommit(item);
      case GitHistoryCommitMenuAction.resetSoft:
        await _resetToCommit(item, GitResetMode.soft);
      case GitHistoryCommitMenuAction.resetMixed:
        await _resetToCommit(item, GitResetMode.mixed);
      case GitHistoryCommitMenuAction.resetHard:
        await _resetToCommit(item, GitResetMode.hard);
      case GitHistoryCommitMenuAction.addTag:
      case GitHistoryCommitMenuAction.createBranch:
      case GitHistoryCommitMenuAction.openInWorktree:
      case GitHistoryCommitMenuAction.cherryPick:
      case GitHistoryCommitMenuAction.dropCommit:
      case GitHistoryCommitMenuAction.mergeIntoCurrentBranch:
      case GitHistoryCommitMenuAction.rebaseCurrentBranch:
      case GitHistoryCommitMenuAction.createArchive:
        break;
    }
  }

  Future<void> _handleCommitTap(GitHistoryItem item) async {
    final beside = isOpenBesideModifierPressed(Theme.of(context).platform);
    if (!beside && _isCompareModifierPressed) {
      final anchor = _compareAnchorId;
      if (anchor == null) {
        _setSurfaceState(() => _compareAnchorId = item.id);
        return;
      }
      if (anchor == item.id) {
        return;
      }
      _setSurfaceState(() => _compareAnchorId = null);
      await _openCommitRange(anchor, item);
      return;
    }
    if (_compareAnchorId != null) {
      _setSurfaceState(() => _compareAnchorId = null);
    }
    await _openCommit(item, beside: beside);
  }

  bool get _isCompareModifierPressed {
    final keyboard = HardwareKeyboard.instance;
    return Platform.isMacOS
        ? keyboard.isMetaPressed
        : keyboard.isControlPressed;
  }

  Future<void> _openCommit(GitHistoryItem item, {bool beside = false}) {
    return _openCommitComparison(
      item: item,
      beside: beside,
      cacheKey: item.id,
      load: () => ref
          .read(gitBackendProvider)
          .commitCompare(path: _sourceControlScope.path, commitId: item.id),
    );
  }

  Future<void> _openCommitRange(String anchorId, GitHistoryItem item) {
    return _openCommitComparison(
      item: item,
      cacheKey: _rangeCompareCacheKey(anchorId, item.id),
      load: () => ref
          .read(gitBackendProvider)
          .compareRange(
            path: _sourceControlScope.path,
            baseRef: anchorId,
            headRef: item.id,
          ),
    );
  }

  Future<void> _openCommitComparison({
    required GitHistoryItem item,
    required String cacheKey,
    required Future<GitCommitCompareResult> Function() load,
    bool beside = false,
  }) async {
    final originTabId = widget.tab.id;
    final workspace = widget.workspace;
    final sourceControlScope = _sourceControlScope;
    try {
      final compare = _compareCache[cacheKey] ?? await load();
      if (!mounted ||
          widget.tab.id != originTabId ||
          widget.workspace.id != workspace.id ||
          _sourceControlScope.path != sourceControlScope.path) {
        return;
      }
      if (compare.summary.status != GitCommitCompareStatus.ready) {
        throw GitInternalException(
          compare.summary.errorMessage ?? 'Failed to load commit diff.',
        );
      }
      _compareCache[cacheKey] = compare;
      final fileHistoryPath = widget.tab.gitHistoryFilePath;
      final fileEntry = fileHistoryPath == null
          ? null
          : _fileHistoryCompareEntry(compare.entries, fileHistoryPath);
      final sourcePath = fileHistoryPath == null
          ? null
          : fileEntry?.path ?? fileHistoryPath;
      final relativePath = _sourceControlScope.toWorkspaceRelativePath(
        sourcePath,
      );
      final oldPath = _sourceControlScope.toWorkspaceRelativePath(
        fileEntry?.oldPath,
      );
      if (WorkspaceGitReviewScope.maybeOf(context) case final review?) {
        final now = DateTime.now();
        review.openDiff(
          WorkspaceTabRecord(
            id: '$originTabId:$cacheKey',
            workspaceId: workspace.id,
            title: item.subject,
            kind: .gitDiff,
            createdAt: now,
            updatedAt: now,
            payload: <String, Object?>{
              workspaceTabGitDiffSourcePayloadKey:
                  WorkspaceGitDiffSource.commit.key,
              workspaceTabGitDiffScopePayloadKey: WorkspaceGitDiffScope.all.key,
              workspaceTabGitDiffRootPayloadKey:
                  ?_sourceControlScope.relativeRoot,
              workspaceTabGitDiffCommitOidPayloadKey: compare.summary.commitOid,
              workspaceTabGitDiffParentOidPayloadKey:
                  ?compare.summary.parentOid,
              workspaceTabGitDiffCompareRefPayloadKey:
                  compare.summary.compareRef,
              workspaceTabGitDiffCommitSubjectPayloadKey: item.subject,
              workspaceTabGitDiffCommitMessagePayloadKey: item.message,
            },
          ),
        );
        return;
      }
      await ref
          .read(workbenchControllerProvider.notifier)
          .openGitCommitDiffTab(
            workspace: workspace,
            relativePath: relativePath,
            oldPath: oldPath,
            scope: fileHistoryPath == null ? .all : .file,
            gitDiffRoot: _sourceControlScope.relativeRoot,
            commitOid: compare.summary.commitOid,
            parentOid: compare.summary.parentOid,
            compareRef: compare.summary.compareRef,
            subject: item.subject,
            message: item.message,
            beside: beside,
            originTabId: originTabId,
          );
    } catch (error) {
      if (mounted) {
        AleraToast.show(
          context,
          message: context.tr(gitHistoryErrorMessage(error)),
          tone: .error,
        );
      }
    }
  }

  GitCommitChangeEntry? _fileHistoryCompareEntry(
    List<GitCommitChangeEntry> entries,
    String filePath,
  ) {
    for (final entry in entries) {
      if (entry.path == filePath || entry.oldPath == filePath) {
        return entry;
      }
    }
    return null;
  }

  String _rangeCompareCacheKey(String anchorId, String headId) =>
      '\u0000git-history-range\u0000$anchorId\u0000$headId';

  Future<void> _refreshAfterGitHistoryMutation() async {
    _compareCache.clear();
    await _reload();
    if (!mounted) {
      return;
    }
    await _withSourceControl((notifier) => notifier.refresh());
  }

  Future<void> _checkoutCommit(GitHistoryItem item) async {
    final confirmed = await showGitCheckoutCommitConfirmation(context, item);
    if (!confirmed || !mounted) {
      return;
    }
    await _runCommitMutation(
      (notifier) => notifier.checkoutCommit(item.id),
      context.trTemplate('Checked out {name}', {
        'name': gitHistoryItemShortId(item),
      }),
    );
  }

  Future<void> _revertCommit(GitHistoryItem item) async {
    final confirmed = await showGitRevertCommitConfirmation(context, item);
    if (!confirmed || !mounted) {
      return;
    }
    // First parent is the mainline convention for merge reverts.
    await _runCommitMutation(
      (notifier) => notifier.revertCommit(
        item.id,
        mainlineParent: item.parentIds.length > 1 ? 1 : null,
      ),
      context.trTemplate('Reverted {commit}', {
        'commit': gitHistoryItemShortId(item),
      }),
    );
  }

  Future<void> _resetToCommit(GitHistoryItem item, GitResetMode mode) async {
    final confirmed = await showGitResetToCommitConfirmation(
      context,
      item,
      mode,
    );
    if (!confirmed || !mounted) {
      return;
    }
    await _runCommitMutation(
      (notifier) => notifier.resetToCommit(item.id, mode: mode),
      context.trTemplate('Reset to {commit}', {
        'commit': gitHistoryItemShortId(item),
      }),
    );
  }

  Future<void> _runCommitMutation(
    Future<void> Function(WorkspaceSourceControlController notifier) action,
    String successMessage,
  ) async {
    try {
      await _withSourceControl(action);
      if (!mounted) {
        return;
      }
      AleraToast.show(
        context,
        message: context.tr(successMessage),
        tone: .success,
      );
      _compareCache.clear();
      await _reload();
    } catch (error) {
      if (mounted) {
        AleraToast.show(
          context,
          message: context.tr(error.toString()),
          tone: .error,
        );
      }
    }
  }

  // The source-control controller is auto-disposed when nobody listens, and
  // this tab may run without the source-control panel mounted. A manual
  // subscription keeps the notifier alive for the duration of the call.
  Future<T> _withSourceControl<T>(
    Future<T> Function(WorkspaceSourceControlController notifier) action,
  ) async {
    final provider = workspaceSourceControlControllerProvider(
      _sourceControlScope.path,
    );
    final subscription = ref.listenManual(provider, (_, _) {});
    try {
      return await action(ref.read(provider.notifier));
    } finally {
      subscription.close();
    }
  }

  Future<void> _openRefMenu(
    GitHistoryItemRef itemRef,
    Offset globalPosition,
  ) async {
    final isCurrentBranch = _currentRef?.id == itemRef.id;
    final isCurrentUpstream = gitHistoryRefMatchesUpstream(
      itemRef,
      remoteRef: _remoteRef,
    );
    final action = await showGitHistoryRefMenu(
      context,
      itemRef,
      globalPosition,
      isCurrentBranch: isCurrentBranch,
      canPullIntoCurrentBranch: isCurrentUpstream,
      canCompareBranches: true,
      canCompareWithCurrentBranch:
          !isCurrentBranch &&
          _currentBranch != null &&
          _currentBranch != 'HEAD',
      hasExistingWorktree:
          _sourceControlScope.isWorkspaceRoot &&
          existingWorktreeForBranch(
                state: ref.read(workbenchControllerProvider),
                currentWorkspace: widget.workspace,
                branch: itemRef.name,
              ) !=
              null,
    );
    if (!mounted || action == null) {
      return;
    }
    if (action == GitHistoryRefMenuAction.compareWithBranch) {
      await _openBranchCompare(initialHeadRef: itemRef.name);
      return;
    }
    if (action == GitHistoryRefMenuAction.compareFilesWithCurrentBranch) {
      await _compareFilesWithCurrentBranch(itemRef.name);
      return;
    }
    await runGitHistoryRefMenuAction(
      context: context,
      backend: ref.read(gitBackendProvider),
      path: _sourceControlScope.path,
      itemRef: itemRef,
      action: action,
      isCurrentBranch: isCurrentBranch,
      isCurrentUpstream: isCurrentUpstream,
      currentBranch: _currentRef?.name,
      onSwitchBranch: (_) => _switchToRef(itemRef),
      onCopyName: _copyCommitText,
      onPull: () => _withSourceControl((notifier) => notifier.pull()),
      onMutationSuccess: _refreshAfterHistoryMutation,
      onCreateWorktree: _createWorktreeFromHistory,
      errorMessage: (error) => error.toString(),
    );
  }

  /// Creates a linked-worktree workspace through the catalog owner so the
  /// result lands in the workspace graph and is selected like any workspace
  /// created from the sidebar flow.
  Future<void> _createWorktreeFromHistory({
    required String sourceBranch,
    required String newBranchName,
    required bool reuseExistingBranch,
  }) async {
    final project = ref
        .read(workbenchControllerProvider)
        .projects
        .where((candidate) => candidate.id == widget.workspace.projectId)
        .firstOrNull;
    if (project == null) {
      if (mounted) {
        AleraToast.show(
          context,
          message: context.tr('Could not create a worktree: project not found'),
          tone: .error,
        );
      }
      return;
    }
    await ref
        .read(workbenchControllerProvider.notifier)
        .createWorkspace(
          project: project,
          sourceBranch: sourceBranch,
          newBranchName: newBranchName,
          reuseExistingBranch: reuseExistingBranch,
          name: newBranchName,
        );
    if (!mounted) {
      return;
    }
    AleraToast.show(
      context,
      message: context.trTemplate('Created workspace {branch}', {
        'branch': newBranchName,
      }),
      tone: .success,
    );
  }

  Future<void> _switchToRef(GitHistoryItemRef itemRef) async {
    final project = ref
        .read(workbenchControllerProvider)
        .projects
        .where((candidate) => candidate.id == widget.workspace.projectId)
        .firstOrNull;
    if (project == null) {
      if (mounted) {
        AleraToast.show(
          context,
          message: context.trTemplate(
            'Could not switch to {branch}: project not found',
            {'branch': itemRef.name},
          ),
          tone: .error,
        );
      }
      return;
    }
    try {
      if (_sourceControlScope.isWorkspaceRoot) {
        final outcome = await ref
            .read(workbenchControllerProvider.notifier)
            .switchBranchOrSelectWorktree(
              project: project,
              workspace: widget.workspace,
              branch: itemRef.name,
            );
        if (outcome == BranchWorkspaceNavigationResult.selectedWorktree) {
          return;
        }
      } else {
        await ref
            .read(gitBackendProvider)
            .checkoutBranch(
              path: _sourceControlScope.path,
              branch: itemRef.name,
            );
      }
      if (!mounted) {
        return;
      }
      AleraToast.show(
        context,
        message: context.trTemplate('Switched to {branch}', {
          'branch': itemRef.name,
        }),
        tone: .success,
      );
      _compareCache.clear();
      await _reload();
      if (!mounted) {
        return;
      }
      await _withSourceControl((notifier) => notifier.refresh());
    } catch (error) {
      if (mounted) {
        AleraToast.show(
          context,
          message: context.tr(error.toString()),
          tone: .error,
        );
      }
    }
  }

  Future<void> _copyCommitText(String text, String label) async {
    try {
      await Clipboard.setData(ClipboardData(text: text));
      if (!mounted) {
        return;
      }
      AleraToast.show(
        context,
        message: context.trTemplate('{label} copied', {
          'label': context.tr(label),
        }),
        tone: .success,
      );
    } catch (_) {
      if (!mounted) {
        return;
      }
      AleraToast.show(
        context,
        message: context.trTemplate('Could not copy {label}', {
          'label': context.tr(label),
        }),
        tone: .error,
      );
    }
  }
}
