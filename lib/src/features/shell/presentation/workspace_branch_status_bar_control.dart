part of 'alera_shell_page.dart';

class const WorkspaceBranchStatusBarControl({
  super.key,
  required final Workspace workspace,
  required final WorkspaceSourceControlScope sourceControlScope,
  required final Future<void> Function(String branch) onSwitchBranch,
  final Future<void> Function(String branch)? onCompareWithCurrentBranch,
  final Future<void> Function(String oldBranch, String newBranch)?
  onRenameBranch,
  final VoidCallback? onOpenCommitGraph,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<WorkspaceBranchStatusBarControl> createState() =>
      _WorkspaceBranchStatusBarControlState();
}

class _WorkspaceBranchStatusBarControlState
    extends ConsumerState<WorkspaceBranchStatusBarControl> {
  final MenuController _menu = MenuController();
  final TextEditingController _search = TextEditingController();
  final FocusNode _searchFocus = FocusNode(
    debugLabel: 'workspace-branch-search',
  );
  List<String> _branches = const <String>[];
  String? _current;
  String _query = '';
  bool _loading = false;
  bool _switching = false;
  int _generation = 0;

  // Comparing and merging require a different local branch in the switch list.
  static const _copyAction = 'copy';
  static const _renameAction = 'rename';
  static const _compareAction = 'compare';
  static const _mergeAction = 'merge';
  static const _pullAction = 'pull';
  static const _pushAction = 'push';
  static const _switchAction = 'switch';
  static const _deleteAction = 'delete';

  Workspace? _existingWorktree(String branch) {
    if (!widget.sourceControlScope.isWorkspaceRoot) return null;
    return existingWorktreeForBranch(
      state: ref.read(workbenchControllerProvider),
      currentWorkspace: widget.workspace,
      branch: branch,
    );
  }

  @override
  void initState() {
    super.initState();
    _current = _normalizedWorkspaceBranch(widget.workspace.branch);
    unawaited(_loadBranches());
  }

  @override
  void didUpdateWidget(covariant WorkspaceBranchStatusBarControl oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.sourceControlScope.path != widget.sourceControlScope.path) {
      _current = _normalizedWorkspaceBranch(widget.workspace.branch);
      _branches = const <String>[];
      unawaited(_loadBranches());
      return;
    }
    if (oldWidget.workspace.branch != widget.workspace.branch) {
      _current =
          _normalizedWorkspaceBranch(widget.workspace.branch) ?? _current;
    }
  }

  @override
  void dispose() {
    _generation += 1;
    _search.dispose();
    _searchFocus.dispose();
    super.dispose();
  }

  Future<void> _loadBranches() async {
    final generation = ++_generation;
    if (mounted) setState(() => _loading = true);
    try {
      final backend = ref.read(gitBackendProvider);
      final path = widget.sourceControlScope.path;
      final current = await backend.currentBranch(path);
      final branches = await backend.listBranches(path);
      var remotes = const <GitRemote>[];
      try {
        remotes = await backend.listRemotes(path);
      } on Object {
        // Keep local branch discovery usable when remote metadata is unavailable.
      }
      if (!mounted || generation != _generation) return;
      final localBranches = filterWorkspaceLocalBranches(
        branches: branches,
        currentBranch: current,
        remoteNames: <String>[for (final remote in remotes) remote.name],
      );
      setState(() {
        _branches = localBranches;
        _current = _normalizedWorkspaceBranch(current) ?? _current;
        _loading = false;
      });
    } on Object {
      if (mounted && generation == _generation) {
        setState(() => _loading = false);
      }
    }
  }

  void _openMenu() {
    if (_switching) return;
    _search.clear();
    if (_query.isNotEmpty) setState(() => _query = '');
    _menu.open();
    unawaited(_loadBranches());
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _searchFocus.requestFocus();
    });
  }

  Future<void> _copyBranchName(String branch) async {
    await Clipboard.setData(ClipboardData(text: branch));
    if (mounted) {
      AleraToast.show(
        context,
        message: context.trTemplate('Copied branch name: {branch}', {
          'branch': branch,
        }),
      );
    }
  }

  Future<void> _showBranchContextMenu(Offset position, String branch) async {
    final canCompare =
        widget.onCompareWithCurrentBranch != null &&
        !_switching &&
        branch != _current &&
        _current != null &&
        _current != 'HEAD';
    final canMerge =
        !_switching &&
        branch != _current &&
        _current != null &&
        _current != 'HEAD';
    final selected = await showMenu<String>(
      context: context,
      position: RelativeRect.fromLTRB(
        position.dx,
        position.dy,
        position.dx,
        position.dy,
      ),
      items: <PopupMenuEntry<String>>[
        if (branch != _current && !_switching)
          PopupMenuItem<String>(
            key: ValueKey<String>('workspace-branch-switch:$branch'),
            value: _switchAction,
            child: Text(
              context.tr(
                _existingWorktree(branch) != null
                    ? 'Switch to Worktree'
                    : 'Switch to Branch',
              ),
            ),
          ),
        if (branch != _current && !_switching) const PopupMenuDivider(),
        PopupMenuItem<String>(
          key: ValueKey<String>('workspace-branch-pull:$branch'),
          value: _pullAction,
          child: Text(context.tr('Pull Branch')),
        ),
        PopupMenuItem<String>(
          key: ValueKey<String>('workspace-branch-push:$branch'),
          value: _pushAction,
          child: Text(context.tr('Push Branch')),
        ),
        const PopupMenuDivider(),
        PopupMenuItem<String>(
          value: _copyAction,
          child: Text(context.tr('Copy Branch Name')),
        ),
        if (widget.onRenameBranch != null && !_switching)
          PopupMenuItem<String>(
            key: ValueKey<String>('workspace-branch-rename:$branch'),
            value: _renameAction,
            child: Text(context.tr('Rename Branch...')),
          ),
        if (canCompare)
          PopupMenuItem<String>(
            key: ValueKey<String>(
              'workspace-branch-compare-with-current:$branch',
            ),
            value: _compareAction,
            child: Text(context.tr('Compare Files with Current Branch')),
          ),
        if (canMerge)
          PopupMenuItem<String>(
            key: ValueKey<String>('workspace-branch-merge-to:$branch'),
            value: _mergeAction,
            child: Text(context.tr('Merge into Current Branch')),
          ),
        const PopupMenuDivider(),
        PopupMenuItem<String>(
          key: ValueKey<String>('workspace-branch-delete:$branch'),
          value: _deleteAction,
          // Git refuses to delete a branch that a checkout still uses.
          enabled:
              !_switching &&
              branch != _current &&
              _branches.contains(branch) &&
              _existingWorktree(branch) == null,
          child: Text(context.tr('Delete Branch')),
        ),
      ],
    );
    if (!mounted) return;
    if (selected == _switchAction) {
      _selectBranch(branch);
    } else if (selected == _pullAction) {
      await _synchronizeBranch(branch, pull: true);
    } else if (selected == _pushAction) {
      await _synchronizeBranch(branch, pull: false);
    } else if (selected == _copyAction) {
      await _copyBranchName(branch);
    } else if (selected == _renameAction) {
      await _renameBranch(branch);
    } else if (selected == _compareAction) {
      await _compareWithCurrentBranch(branch);
    } else if (selected == _mergeAction) {
      await _mergeIntoCurrentBranch(branch);
    } else if (selected == _deleteAction) {
      await _deleteBranch(branch);
    }
  }

  Future<void> _synchronizeBranch(String branch, {required bool pull}) async {
    if (_switching) return;
    _menu.close();
    setState(() => _switching = true);
    final path = widget.sourceControlScope.path;
    try {
      final backend = ref.read(gitBackendProvider);
      if (pull) {
        await backend.pullBranch(path: path, branch: branch);
      } else {
        await backend.pushBranch(path: path, branch: branch);
      }
      if (!mounted) return;
      ref.invalidate(workspaceSourceControlControllerProvider(path));
      await _loadBranches();
      if (mounted) {
        AleraToast.show(
          context,
          message: context.trTemplate(
            pull ? 'Pulled {branch}' : 'Pushed {branch}',
            {'branch': branch},
          ),
          tone: .success,
        );
      }
    } catch (error) {
      if (mounted) {
        AleraToast.show(context, message: error.toString(), tone: .error);
      }
    } finally {
      if (mounted) setState(() => _switching = false);
    }
  }

  Future<void> _renameBranch(String oldBranch) async {
    final rename = widget.onRenameBranch;
    if (_switching || rename == null) return;
    _menu.close();
    final enteredName = await showRenameDialog(
      context,
      title: context.tr('Rename Branch'),
      labelText: context.tr('Branch Name'),
      initialValue: oldBranch,
      confirmLabel: context.tr('Rename'),
    );
    if (!mounted || enteredName == null) return;
    final newBranch = enteredName.trim();
    if (newBranch.isEmpty || newBranch == oldBranch) return;
    setState(() => _switching = true);
    try {
      await rename(oldBranch, newBranch);
      if (!mounted) return;
      await _loadBranches();
      if (mounted) {
        AleraToast.show(
          context,
          message: context.trTemplate('Renamed {old} to {new}', {
            'old': oldBranch,
            'new': newBranch,
          }),
          tone: .success,
        );
      }
    } catch (error) {
      if (mounted) {
        AleraToast.show(context, message: error.toString(), tone: .error);
      }
    } finally {
      if (mounted) setState(() => _switching = false);
    }
  }

  Future<void> _deleteBranch(String branch) async {
    if (_switching || branch == _current) return;
    _menu.close();
    final path = widget.sourceControlScope.path;
    try {
      final deleted = await confirmAndDeleteLocalBranch(
        context: context,
        backend: ref.read(gitBackendProvider),
        path: path,
        branch: branch,
        onBusyChanged: (busy) {
          if (mounted) setState(() => _switching = busy);
        },
      );
      if (!mounted || !deleted) return;
      ref.invalidate(workspaceSourceControlControllerProvider(path));
      await _loadBranches();
      if (mounted) {
        AleraToast.show(
          context,
          message: context.trTemplate('Deleted branch {branch}', {
            'branch': branch,
          }),
          tone: .success,
        );
      }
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

  Future<void> _compareWithCurrentBranch(String branch) async {
    if (_switching || widget.onCompareWithCurrentBranch == null) return;
    _menu.close();
    setState(() => _switching = true);
    try {
      await widget.onCompareWithCurrentBranch!(branch);
    } catch (error) {
      if (mounted) {
        AleraToast.show(context, message: error.toString(), tone: .error);
      }
    } finally {
      if (mounted) setState(() => _switching = false);
    }
  }

  Future<void> _mergeIntoCurrentBranch(String source) async {
    if (_switching) return;
    final path = widget.sourceControlScope.path;
    final target = await ref.read(gitBackendProvider).currentBranch(path);
    if (!mounted || target.isEmpty || target == 'HEAD' || source == target) {
      return;
    }
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        title: Text(
          dialogContext.trTemplate('Merge {branch} into {current}?', {
            'branch': source,
            'current': target,
          }),
        ),
        content: Text(
          dialogContext.trTemplate(
            'Merge committed changes from {source} into {target} in the current workspace. Uncommitted changes or existing conflicts must be resolved first.',
            {'source': source, 'target': target},
          ),
        ),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.of(dialogContext).pop(false),
            child: Text(dialogContext.tr('Cancel')),
          ),
          FilledButton(
            onPressed: () => Navigator.of(dialogContext).pop(true),
            child: Text(dialogContext.tr('Merge')),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted) return;
    final activeWorkspaceId = ref
        .read(workbenchControllerProvider)
        .activeWorkspaceId;
    if (activeWorkspaceId != null && activeWorkspaceId != widget.workspace.id) {
      return;
    }
    _menu.close();
    setState(() => _switching = true);
    try {
      final backend = ref.read(gitBackendProvider);
      final result = await BranchMergeIntoCurrentService(
        backend,
      ).merge(path: path, sourceBranch: source, expectedCurrentBranch: target);
      if (!mounted) return;
      ref.invalidate(workspaceSourceControlControllerProvider(path));
      if (result.conflicted) {
        final inProgress = await backend
            .mergeInProgress(path)
            .catchError((_) => false);
        if (!mounted) return;
        if (inProgress) {
          // Clear the status-bar spinner before presenting the modal so the
          // background chrome does not look frozen while resolving conflicts.
          setState(() => _switching = false);
          final outcome = await showWorkspaceGitMergeResolutionDialog(
            context,
            path: path,
            sourceBranch: source,
            targetBranch: target,
          );
          if (!mounted) return;
          ref.invalidate(workspaceSourceControlControllerProvider(path));
          if (outcome == MergeResolutionOutcome.unresolved || outcome == null) {
            final workbench = ref.read(workbenchControllerProvider.notifier);
            workbench.setRightSidebarVisible(true);
            workbench.setContextPanelTab(WorkbenchContextPanelTab.gitDiff);
          }
          unawaited(_loadBranches());
          return;
        }
      }
      AleraToast.show(
        context,
        message: result.conflicted
            ? context.trTemplate(
                'Merge conflicts in {branch}. Resolve them in Source Control.',
                {'branch': target},
              )
            : context.trTemplate('Merged {source} into {target}', {
                'source': source,
                'target': target,
              }),
        tone: result.conflicted ? .error : .success,
      );
      unawaited(_loadBranches());
    } catch (error) {
      if (mounted) {
        ref.invalidate(workspaceSourceControlControllerProvider(path));
        AleraToast.show(context, message: error.toString(), tone: .error);
      }
    } finally {
      if (mounted) setState(() => _switching = false);
    }
  }

  bool _hasUnsavedEditorChanges(String workspaceId) {
    final tabs = ref.read(workbenchControllerProvider).tabsFor(workspaceId);
    if (tabs.isEmpty) return false;
    final editorSessions = ref.read(editorSessionRegistryProvider);
    return tabs.any((tab) => editorSessions.isDirty(tab.id));
  }

  Future<void> _createBranch() async {
    if (_switching) return;
    _menu.close();
    final path = widget.sourceControlScope.path;
    final workspaceId = widget.workspace.id;
    final git = ref.read(gitBackendProvider);
    final String expectedBranch;
    final GitRepositoryState repoState;
    var hasPendingChanges = false;
    try {
      expectedBranch = await git.currentBranch(path);
      repoState = await git.repositoryState(path);
      try {
        hasPendingChanges = (await git.status(path)).entries.isNotEmpty;
      } on Object {
        // BranchCreateLocalService re-validates working-tree cleanliness before
        // switching if the preflight status read could not complete.
      }
    } catch (error) {
      if (mounted) {
        AleraToast.show(context, message: error.toString(), tone: .error);
      }
      return;
    }
    if (!mounted) return;
    if (!repoState.hasHeadCommit) {
      AleraToast.show(
        context,
        message: context.tr('A branch requires an existing commit.'),
        tone: .error,
      );
      return;
    }
    if (repoState.hasConflicts || repoState.mergeInProgress) {
      AleraToast.show(
        context,
        message: context.tr(
          'Finish the current Git operation before creating a branch.',
        ),
        tone: .error,
      );
      return;
    }
    final input = await showWorkspaceBranchCreateDialog(
      context,
      currentBranch: expectedBranch,
      existingBranches: _branches.toSet(),
      validateBranchName: git.isValidBranchName,
      hasPendingChanges: hasPendingChanges,
      hasUnsavedEditorChanges: () => _hasUnsavedEditorChanges(workspaceId),
      unsavedChangesListenable: ref.read(editorSessionRegistryProvider),
    );
    if (!mounted || input == null) return;
    final activeWorkspaceBeforeCreate = ref
        .read(workbenchControllerProvider)
        .activeWorkspaceId;
    if (activeWorkspaceBeforeCreate != null &&
        activeWorkspaceBeforeCreate != workspaceId) {
      return;
    }
    setState(() => _switching = true);
    try {
      final result = await BranchCreateLocalService(git).create(
        path: path,
        expectedCurrentBranch: expectedBranch,
        branchName: input.name,
        switchAfterCreate: input.switchAfterCreate,
        switchToBranch: widget.onSwitchBranch,
        hasUnsavedEditorChanges: () => _hasUnsavedEditorChanges(workspaceId),
      );
      if (!mounted) return;
      ref.invalidate(workspaceSourceControlControllerProvider(path));
      final activeWorkspaceAfterCreate = ref
          .read(workbenchControllerProvider)
          .activeWorkspaceId;
      final stillActive =
          activeWorkspaceAfterCreate == null ||
          activeWorkspaceAfterCreate == workspaceId;
      if (result.switched && stillActive) {
        setState(() => _current = result.branch);
      }
      await _loadBranches();
      if (!mounted) return;
      if (result.switchError != null) {
        AleraToast.show(
          context,
          message: context.trTemplate(
            'Created local branch {branch}, but did not switch: {error}',
            {'branch': result.branch, 'error': context.tr(result.switchError!)},
          ),
          tone: .error,
        );
      } else if (result.switched) {
        AleraToast.show(
          context,
          message: context.trTemplate(
            'Created and switched to local branch {branch}',
            {'branch': result.branch},
          ),
          tone: .success,
        );
      } else {
        AleraToast.show(
          context,
          message: context.trTemplate('Created local branch {branch}', {
            'branch': result.branch,
          }),
          tone: .success,
        );
      }
    } on BranchCreateLocalException catch (error) {
      if (mounted) {
        AleraToast.show(
          context,
          message: context.tr(error.message),
          tone: .error,
        );
        unawaited(_loadBranches());
      }
    } catch (error) {
      if (mounted) {
        AleraToast.show(context, message: error.toString(), tone: .error);
        unawaited(_loadBranches());
      }
    } finally {
      if (mounted) setState(() => _switching = false);
    }
  }

  void _selectBranch(String branch) {
    _menu.close();
    if (_switching || branch == _current) return;
    unawaited(_switchBranch(branch));
  }

  Future<void> _switchBranch(String branch) async {
    setState(() => _switching = true);
    try {
      await widget.onSwitchBranch(branch);
      // Navigation to a different worktree unmounts this status bar; never
      // display the target branch as if the old checkout itself had changed.
      if (mounted &&
          ref.read(workbenchControllerProvider).activeWorkspaceId ==
              widget.workspace.id) {
        setState(() => _current = branch);
      }
    } catch (error) {
      if (mounted) {
        AleraToast.show(context, message: error.toString(), tone: .error);
      }
    } finally {
      if (mounted) setState(() => _switching = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final label =
        _current ??
        _normalizedWorkspaceBranch(widget.workspace.branch) ??
        'HEAD';
    final query = _query.trim().toLowerCase();
    final filtered = _branches
        .where(
          (branch) => query.isEmpty || branch.toLowerCase().contains(query),
        )
        .toList(growable: false);
    final scopeKey = branchFavoritesScopeKey(
      widget.workspace.projectId,
      widget.sourceControlScope.relativeRoot,
    );
    final favorites = ref.watch(
      workbenchControllerProvider.select(
        (state) =>
            state.viewPrefs.favoriteBranchesByRepository[scopeKey] ??
            const <String>{},
      ),
    );
    final visibleCurrent = filtered.where((branch) => branch == _current);
    final pinned = favoriteBranchesFirst(
      filtered.where(
        (branch) => branch != _current && favorites.contains(branch),
      ),
      favorites,
    );
    final pinnedRows = query.isEmpty
        ? buildWorkspaceBranchTreeRows(pinned.toList(), namespace: 'favorite')
        : <WorkspaceBranchTreeRow>[
            for (final branch in pinned)
              WorkspaceBranchTreeRow(
                segment: branch,
                fullPath: branch,
                namespace: 'favorite',
                branch: branch,
                depth: 0,
                hasChildren: false,
              ),
          ];
    final rows = <WorkspaceBranchTreeRow>[
      // The checked-out branch always leads, even when other branches are
      // favorited. Never duplicate it in the favorites or tree sections.
      for (final branch in visibleCurrent)
        WorkspaceBranchTreeRow(
          segment: branch,
          fullPath: branch,
          branch: branch,
          depth: 0,
          hasChildren: false,
        ),
      ...pinnedRows,
      ...buildWorkspaceBranchTreeRows(
        filtered
            .where(
              (branch) => branch != _current && !favorites.contains(branch),
            )
            .toList(),
        namespace: 'branch',
      ),
    ];

    // Two sections can hold folders of the same name, so each is named once
    // favorites split the list.
    final currentCount = visibleCurrent.length;
    final sections = <int, String>{
      if (pinnedRows.isNotEmpty) ...<int, String>{
        if (currentCount > 0) 0: 'Current Branch',
        currentCount: 'Favorite Branches',
        if (rows.length > currentCount + pinnedRows.length)
          currentCount + pinnedRows.length: 'Other Branches',
      },
    };

    final branchMenu = MenuAnchor(
      controller: _menu,
      menuChildren: <Widget>[
        SizedBox(
          key: const ValueKey<String>('workspace-branch-menu'),
          width: 288,
          height: 300,
          child: Padding(
            padding: const EdgeInsets.all(AleraTokens.space6),
            child: Column(
              children: <Widget>[
                SizedBox(
                  height: 30,
                  width: double.infinity,
                  child: TextButton.icon(
                    key: const ValueKey<String>('workspace-branch-create'),
                    onPressed: _switching
                        ? null
                        : () => unawaited(_createBranch()),
                    style: TextButton.styleFrom(
                      alignment: Alignment.centerLeft,
                      padding: const EdgeInsets.symmetric(
                        horizontal: AleraTokens.space6,
                      ),
                      minimumSize: const Size(0, 30),
                      tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                    ),
                    icon: const Icon(AleraIcons.add, size: 14),
                    label: Text(
                      context.tr('Create Local Branch'),
                      maxLines: 1,
                      overflow: .ellipsis,
                      style: const TextStyle(fontSize: 12),
                    ),
                  ),
                ),
                const SizedBox(height: AleraTokens.space4),
                SizedBox(
                  height: 34,
                  child: TextField(
                    key: const ValueKey<String>('workspace-branch-search'),
                    controller: _search,
                    focusNode: _searchFocus,
                    textInputAction: .search,
                    style: const TextStyle(fontSize: 12),
                    decoration: InputDecoration(
                      isDense: true,
                      hintText: context.tr('Search branches'),
                      prefixIcon: const Icon(Icons.search, size: 15),
                      prefixIconConstraints: const BoxConstraints(
                        minWidth: 30,
                        minHeight: 30,
                      ),
                      contentPadding: const EdgeInsets.symmetric(
                        horizontal: AleraTokens.space8,
                        vertical: AleraTokens.space6,
                      ),
                      border: const OutlineInputBorder(),
                    ),
                    onChanged: (value) => setState(() => _query = value),
                  ),
                ),
                const SizedBox(height: AleraTokens.space4),
                Expanded(
                  child: _loading && rows.isEmpty
                      ? const Center(
                          child: SizedBox(
                            width: 18,
                            height: 18,
                            child: CircularProgressIndicator(strokeWidth: 2),
                          ),
                        )
                      : rows.isEmpty
                      ? Center(child: Text(context.tr('No matching branches')))
                      : ListView.builder(
                          primary: false,
                          padding: EdgeInsets.zero,
                          itemCount: rows.length,
                          itemBuilder: (context, index) {
                            final row = rows[index];
                            final selected = row.branch == _current;
                            final option = GestureDetector(
                              behavior: HitTestBehavior.translucent,
                              onSecondaryTapDown: row.branch == null
                                  ? null
                                  : (details) => unawaited(
                                      _showBranchContextMenu(
                                        details.globalPosition,
                                        row.branch!,
                                      ),
                                    ),
                              child: MenuItemButton(
                                key: ValueKey<String>(
                                  row.branch == null
                                      ? 'workspace-branch-folder:${row.identity}'
                                      : 'workspace-branch-option:${row.branch}',
                                ),
                                style: ButtonStyle(
                                  backgroundColor: selected
                                      ? WidgetStatePropertyAll(
                                          AleraTokens.accent.withValues(
                                            alpha: 0.12,
                                          ),
                                        )
                                      : null,
                                  minimumSize: const WidgetStatePropertyAll(
                                    Size(0, 32),
                                  ),
                                  maximumSize: const WidgetStatePropertyAll(
                                    Size.fromHeight(32),
                                  ),
                                  padding: const WidgetStatePropertyAll(
                                    EdgeInsets.symmetric(
                                      horizontal: AleraTokens.space4,
                                    ),
                                  ),
                                  tapTargetSize:
                                      MaterialTapTargetSize.shrinkWrap,
                                ),
                                onPressed: row.branch == null
                                    ? null
                                    : () => _selectBranch(row.branch!),
                                child: Padding(
                                  padding: EdgeInsets.only(
                                    left: row.depth * AleraTokens.space12,
                                  ),
                                  child: Row(
                                    children: <Widget>[
                                      SizedBox(
                                        width: 14,
                                        child: selected
                                            ? const Icon(
                                                AleraIcons.check,
                                                size: 14,
                                              )
                                            : row.hasChildren
                                            // Folders are always open.
                                            ? const Icon(
                                                AleraIcons.chevronDown,
                                                size: 12,
                                                color:
                                                    AleraTokens.foregroundFaint,
                                              )
                                            : null,
                                      ),
                                      const SizedBox(width: AleraTokens.space4),
                                      Expanded(
                                        child: Tooltip(
                                          message:
                                              _existingWorktree(
                                                    row.branch ?? '',
                                                  ) !=
                                                  null
                                              ? '${row.fullPath} · ${context.tr('Switch to Worktree')}'
                                              : row.fullPath,
                                          child: Text(
                                            row.segment,
                                            maxLines: 1,
                                            overflow: .ellipsis,
                                            style: TextStyle(
                                              fontSize: 12,
                                              fontWeight: selected
                                                  ? .w700
                                                  : .w400,
                                            ),
                                          ),
                                        ),
                                      ),
                                      if (row.branch != null &&
                                          !selected &&
                                          _existingWorktree(row.branch!) !=
                                              null)
                                        Tooltip(
                                          message: context.tr(
                                            'Switch to Worktree',
                                          ),
                                          child: const Icon(
                                            AleraIcons.folderSpecial,
                                            size: 14,
                                          ),
                                        ),
                                      if (row.branch != null)
                                        AleraIconButton(
                                          key: ValueKey(
                                            'workspace-branch-favorite:${row.branch}',
                                          ),
                                          tooltip:
                                              favorites.contains(row.branch)
                                              ? context.tr(
                                                  'Remove From Favorites',
                                                )
                                              : context.tr('Add To Favorites'),
                                          icon: favorites.contains(row.branch)
                                              ? Icons.star_rounded
                                              : Icons.star_border_rounded,
                                          iconSize: 16,
                                          minSize: 24,
                                          iconColor:
                                              favorites.contains(row.branch)
                                              ? AleraTokens.warning
                                              : AleraTokens.foregroundFaint,
                                          onPressed: () => ref
                                              .read(
                                                workbenchControllerProvider
                                                    .notifier,
                                              )
                                              .toggleBranchFavorite(
                                                scopeKey: scopeKey,
                                                branch: row.branch!,
                                              ),
                                        ),
                                    ],
                                  ),
                                ),
                              ),
                            );
                            final section = sections[index];
                            if (section == null) return option;
                            return Column(
                              crossAxisAlignment: .stretch,
                              mainAxisSize: .min,
                              children: <Widget>[
                                _WorkspaceBranchSection(title: section),
                                option,
                              ],
                            );
                          },
                        ),
                ),
              ],
            ),
          ),
        ),
      ],
      builder: (context, controller, child) => Material(
        color: Colors.transparent,
        child: GestureDetector(
          behavior: HitTestBehavior.translucent,
          onSecondaryTapDown: (details) =>
              unawaited(_showBranchContextMenu(details.globalPosition, label)),
          child: InkWell(
            key: const ValueKey<String>('workspace-branch-status'),
            onTap: _switching
                ? null
                : controller.isOpen
                ? controller.close
                : _openMenu,
            mouseCursor: WidgetStateMouseCursor.clickable,
            child: Tooltip(
              message: '${context.tr('Current Branch')}: $label',
              child: Container(
                height: AleraTokens.statusBarHeight,
                constraints: const BoxConstraints(maxWidth: 192),
                padding: const EdgeInsets.symmetric(
                  horizontal: AleraTokens.space6,
                ),
                decoration: const BoxDecoration(
                  border: Border(
                    left: BorderSide(color: AleraTokens.borderSubtle),
                  ),
                ),
                child: Row(
                  mainAxisSize: .min,
                  children: <Widget>[
                    const Icon(
                      AleraIcons.gitBranch,
                      size: 13,
                      color: AleraTokens.foregroundMuted,
                    ),
                    const SizedBox(width: AleraTokens.space4),
                    Flexible(
                      child: Text(
                        label,
                        maxLines: 1,
                        overflow: .ellipsis,
                        style: AleraTokens.monoStyle.copyWith(fontSize: 10),
                      ),
                    ),
                    const SizedBox(width: AleraTokens.space4),
                    if (_switching || _loading)
                      const SizedBox(
                        width: 10,
                        height: 10,
                        child: CircularProgressIndicator(strokeWidth: 1.5),
                      )
                    else
                      const Icon(
                        AleraIcons.chevronDown,
                        size: 12,
                        color: AleraTokens.foregroundMuted,
                      ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
    final onOpenCommitGraph = widget.onOpenCommitGraph;
    if (onOpenCommitGraph == null) return branchMenu;
    final graphLabel = context.tr('Open Commit Graph');
    return Row(
      mainAxisSize: .min,
      children: <Widget>[
        Flexible(child: branchMenu),
        Semantics(
          button: true,
          label: graphLabel,
          child: Tooltip(
            message: graphLabel,
            child: Material(
              color: Colors.transparent,
              child: InkWell(
                key: const ValueKey<String>('workspace-git-graph-status'),
                onTap: onOpenCommitGraph,
                mouseCursor: WidgetStateMouseCursor.clickable,
                child: Container(
                  height: AleraTokens.statusBarHeight,
                  padding: const EdgeInsets.symmetric(
                    horizontal: AleraTokens.space6,
                  ),
                  decoration: const BoxDecoration(
                    border: Border(
                      left: BorderSide(color: AleraTokens.borderSubtle),
                    ),
                  ),
                  child: const Icon(
                    AleraIcons.gitGraph,
                    size: 13,
                    color: AleraTokens.foregroundMuted,
                  ),
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }
}

String? _normalizedWorkspaceBranch(String? value) {
  final branch = value?.trim();
  return branch == null || branch.isEmpty || branch == 'HEAD' ? null : branch;
}
