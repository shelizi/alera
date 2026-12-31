part of 'workspace_git_diff_panel.dart';

class const _GitDiffGroups({
  required final List<GitChangeGroup> groups,
  required final String filterQuery,
  required final String workspacePath,
  required final GitDiffViewMode viewMode,
  required final bool busy,
  required final Set<String> collapsedSections,
  required final Set<String> collapsedTreeNodes,
  required final Set<String> expandedSubmodules,
  required final Set<String> selectedChangeIds,
  required final void Function(
    String,
    List<String>, {
    required bool contextMenu,
  })
  onSelectDirectory,
  required final Future<void> Function(String, bool) onCopyOrCut,
  required final Future<void> Function(String) onPasteInto,
  required final VoidCallback onNativeDragStarted,
  required final void Function(String, DragUpdateDetails) onNativeDragUpdate,
  required final GlobalKey Function(String) dropKeyForId,
  required final _GitChangeSelectionCallback onSelectEntry,
  required final ValueChanged<String> onToggleSection,
  required final ValueChanged<String> onToggleTreeNode,
  required final ValueChanged<GitChangeEntry> onToggleSubmodule,
  required final OpenGitDiffTabCallback onOpenGitDiff,
  final bool canOpenBeside = false,
  final ValueChanged<String>? onOpenFile,
  final ValueChanged<String>? onOpenWithDefaultApplication,
  final void Function(String path, ExternalEditorKind kind)? onOpenExternally,
  required final ExternalEditorSpec? externalEditor,
  required final List<ExternalEditorSpec> installedExternalEditors,
  required final ValueChanged<String> onRevealInExplorer,
  required final ValueChanged<String> onViewFileHistory,
  required final ValueChanged<String> onCompareLatestGitRevision,
  required final ValueChanged<String> onCompareGitBranch,
  required final void Function(String path, {required bool isDirectory})
  onAddToGitIgnore,
  required final ValueChanged<GitChangeEntry> onStage,
  required final ValueChanged<GitChangeEntry> onUnstage,
  required final ValueChanged<GitChangeEntry> onDiscard,
  required final void Function(GitChangeArea area, String? filePath)
  onStageArea,
  required final void Function(GitChangeArea area, String? filePath)
  onUnstageArea,
  required final void Function(GitChangeArea area, String? filePath)
  onDiscardArea,
  required final ValueChanged<String?> onStagePath,
  required final ValueChanged<String?> onUnstagePath,
  required final ValueChanged<String?> onDiscardPath,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    // Rows must stay lazy: eagerly inflating thousands of entries is what
    // stalls the desktop UI when a workspace reports a large change set.
    final visibleItems = visibleGitSourceFileItems(
      groups: groups,
      viewMode: viewMode,
      collapsedSections: collapsedSections,
      collapsedTreeNodes: collapsedTreeNodes,
    );
    final visibleIds = visibleItems
        .map((item) => item.id)
        .toList(growable: false);
    final selectedEntries = <GitChangeEntry>[
      for (final group in groups)
        for (final entry in group.entries)
          if (selectedChangeIds.contains(entry.id)) entry,
    ];
    return CustomScrollView(
      // The panel is rebuilt whenever its sidebar tab comes back, so the
      // offset lives in the route's PageStorage, one entry per repository.
      key: PageStorageKey<String>('git-diff-changes:$workspacePath'),
      slivers: <Widget>[
        SliverPadding(
          padding: const EdgeInsets.symmetric(vertical: AleraTokens.space6),
          sliver: SliverMainAxisGroup(
            slivers: <Widget>[
              for (final group in groups)
                ..._sliversForGroup(
                  group,
                  visibleIds,
                  visibleItems,
                  selectedEntries,
                ),
            ],
          ),
        ),
      ],
    );
  }

  List<Widget> _sliversForGroup(
    GitChangeGroup group,
    List<String> visibleIds,
    List<GitSourceFileItem> visibleItems,
    List<GitChangeEntry> selectedEntries,
  ) {
    if (group.entries.isEmpty) {
      return const <Widget>[];
    }
    final collapsed = collapsedSections.contains(_sectionKeyForGroup(group));
    return <Widget>[
      SliverPadding(
        padding: const EdgeInsets.only(bottom: AleraTokens.space8),
        sliver: SliverMainAxisGroup(
          slivers: <Widget>[
            SliverToBoxAdapter(
              child: _GitDiffGroupHeader(
                group: group,
                collapsed: collapsed,
                busy: busy,
                onToggleCollapsed: () =>
                    onToggleSection(_sectionKeyForGroup(group)),
                onStage: () => group.unified
                    ? onStagePath(null)
                    : onStageArea(group.area, null),
                onUnstage: () => group.unified
                    ? onUnstagePath(null)
                    : onUnstageArea(group.area, null),
                onDiscard: () => group.unified
                    ? onDiscardPath(null)
                    : onDiscardArea(group.area, null),
                canStage: group.entries.any(
                  (entry) => entry.canStageFromParent,
                ),
                canUnstage: group.entries.any(
                  (entry) => entry.canUnstageFromParent,
                ),
                canDiscard: group.entries.any(
                  (entry) => entry.canDiscardFromParent,
                ),
              ),
            ),
            if (!collapsed)
              viewMode == GitDiffViewMode.flat
                  ? SliverList.builder(
                      itemCount: group.entries.length,
                      itemBuilder: (context, index) => _buildFlatEntry(
                        group,
                        group.entries[index],
                        visibleIds,
                        visibleItems,
                        selectedEntries,
                      ),
                    )
                  : _GitDiffTree(
                      workspacePath: workspacePath,
                      filterQuery: filterQuery,
                      area: group.area,
                      rows: group.treeRows,
                      busy: busy,
                      collapsedTreeNodes: collapsedTreeNodes,
                      expandedSubmodules: expandedSubmodules,
                      selectedChangeIds: selectedChangeIds,
                      visibleItems: visibleItems,
                      onSelectDirectory: (id, contextMenu) => onSelectDirectory(
                        id,
                        visibleIds,
                        contextMenu: contextMenu,
                      ),
                      onCopyOrCut: onCopyOrCut,
                      onPasteInto: onPasteInto,
                      onNativeDragStarted: onNativeDragStarted,
                      onNativeDragUpdate: onNativeDragUpdate,
                      dropKeyForId: dropKeyForId,
                      selectedEntries: selectedEntries,
                      onSelectEntry: (entry, contextMenu) => onSelectEntry(
                        entry,
                        visibleIds,
                        contextMenu: contextMenu,
                      ),
                      onToggleTreeNode: onToggleTreeNode,
                      onToggleSubmodule: onToggleSubmodule,
                      onOpenGitDiff: onOpenGitDiff,
                      canOpenBeside: canOpenBeside,
                      onOpenFile: onOpenFile,
                      onOpenWithDefaultApplication:
                          onOpenWithDefaultApplication,
                      onOpenExternally: onOpenExternally,
                      externalEditor: externalEditor,
                      installedExternalEditors: installedExternalEditors,
                      onRevealInExplorer: onRevealInExplorer,
                      onViewFileHistory: onViewFileHistory,
                      onCompareLatestGitRevision: onCompareLatestGitRevision,
                      onCompareGitBranch: onCompareGitBranch,
                      onAddToGitIgnore: onAddToGitIgnore,
                      onStage: onStage,
                      onUnstage: onUnstage,
                      onDiscard: onDiscard,
                      onStageArea: onStageArea,
                      onUnstageArea: onUnstageArea,
                      onDiscardArea: onDiscardArea,
                      showAreaMarker: group.unified,
                      unified: group.unified,
                      onStagePath: onStagePath,
                      onUnstagePath: onUnstagePath,
                      onDiscardPath: onDiscardPath,
                    ),
          ],
        ),
      ),
    ];
  }

  Widget _buildFlatEntry(
    GitChangeGroup group,
    GitChangeEntry entry,
    List<String> visibleIds,
    List<GitSourceFileItem> visibleItems,
    List<GitChangeEntry> selectedEntries,
  ) {
    final submoduleExpanded = expandedSubmodules.contains(entry.id);
    final children = <Widget>[
      _GitDiffFileRow(
        canOpenBeside: canOpenBeside,
        dropKey: dropKeyForId(entry.id),
        dragAbsolutePaths:
            gitSourceSelectedPaths(
                  visible: visibleItems,
                  selectedIds: selectedChangeIds,
                  clickedId: entry.id,
                )
                .map((path) => _terminalPathForGitEntry(workspacePath, path))
                .toList(growable: false),
        onNativeDragStarted: onNativeDragStarted,
        onNativeDragUpdate: (details) => onNativeDragUpdate(entry.id, details),
        onCopyFiles: () => unawaited(onCopyOrCut(entry.id, false)),
        onCutFiles: () => unawaited(onCopyOrCut(entry.id, true)),
        onPasteFiles: () => unawaited(onPasteInto(entry.id)),
        entry: entry,
        filterQuery: filterQuery,
        absolutePath: _terminalPathForGitEntry(workspacePath, entry.path),
        depth: 0,
        showRelativePath: true,
        showAreaMarker: group.unified,
        busy: busy,
        selected: selectedChangeIds.contains(entry.id),
        selectionCount: selectedEntries.length,
        selectionCanStage: selectedEntries.any(
          (candidate) => candidate.canStageFromParent,
        ),
        selectionCanUnstage: selectedEntries.any(
          (candidate) => candidate.canUnstageFromParent,
        ),
        selectionCanDiscard: selectedEntries.any(
          (candidate) => candidate.canDiscardFromParent,
        ),
        onSelect: (contextMenu) =>
            onSelectEntry(entry, visibleIds, contextMenu: contextMenu),
        onOpenFile: onOpenFile == null ? null : () => onOpenFile!(entry.path),
        onOpenWithDefaultApplication: onOpenWithDefaultApplication == null
            ? null
            : () => onOpenWithDefaultApplication!(entry.path),
        onOpenExternally: onOpenExternally == null
            ? null
            : (kind) => onOpenExternally!(entry.path, kind),
        externalEditor: externalEditor,
        installedExternalEditors: installedExternalEditors,
        onRevealInExplorer: () => onRevealInExplorer(entry.path),
        onViewFileHistory: () => onViewFileHistory(entry.path),
        onCompareLatestGitRevision: () =>
            onCompareLatestGitRevision(entry.path),
        onCompareGitBranch: () => onCompareGitBranch(entry.path),
        onAddToGitIgnore: () =>
            onAddToGitIgnore(entry.path, isDirectory: false),
        onStage: onStage,
        onUnstage: onUnstage,
        onDiscard: onDiscard,
        submoduleExpanded: submoduleExpanded,
        onToggleSubmodule: () => onToggleSubmodule(entry),
        onTap: entry.isSubmoduleWorktreeOnly
            ? () => onToggleSubmodule(entry)
            : () => unawaited(
                onOpenGitDiff(
                  relativePath: entry.path,
                  area: entry.area,
                  scope: .file,
                  preview: true,
                ),
              ),
      ),
      if (entry.isExpandableSubmodule && submoduleExpanded)
        _SubmoduleChanges(
          workspacePath: workspacePath,
          filterQuery: filterQuery,
          entry: entry,
          depth: 1,
          busy: busy,
          onOpenGitDiff: onOpenGitDiff,
          canOpenBeside: canOpenBeside,
          onOpenFile: onOpenFile,
          onOpenWithDefaultApplication: onOpenWithDefaultApplication,
          onOpenExternally: onOpenExternally,
          externalEditor: externalEditor,
          installedExternalEditors: installedExternalEditors,
          onRevealInExplorer: onRevealInExplorer,
        ),
    ];
    if (children.length == 1) {
      return children.single;
    }
    return Column(
      crossAxisAlignment: .stretch,
      mainAxisSize: .min,
      children: children,
    );
  }
}

String _sectionKeyForGroup(GitChangeGroup group) {
  return group.unified ? 'section:unified' : 'section:${group.area.key}';
}

class const _GitDiffGroupHeader({
  required final GitChangeGroup group,
  required final bool collapsed,
  required final bool busy,
  required final VoidCallback onToggleCollapsed,
  required final VoidCallback onStage,
  required final VoidCallback onUnstage,
  required final VoidCallback onDiscard,
  required final bool canStage,
  required final bool canUnstage,
  required final bool canDiscard,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return _GitDiffBaseRow(
      depth: 0,
      onTap: onToggleCollapsed,
      child: Row(
        children: <Widget>[
          Icon(
            collapsed ? AleraIcons.chevronRight : AleraIcons.chevronDown,
            size: 14,
            color: AleraTokens.foregroundMuted,
          ),
          const SizedBox(width: AleraTokens.space4),
          Expanded(
            child: Text(
              _sectionTitle(context, group.label),
              style: Theme.of(context).textTheme.labelSmall
                  ?.copyWith(color: AleraTokens.foregroundMuted),
            ),
          ),
          Text(
            '${group.entries.length}',
            style: Theme.of(context).textTheme.labelSmall
                ?.copyWith(color: AleraTokens.foregroundFaint),
          ),
          const SizedBox(width: AleraTokens.space6),
          _AreaActions(
            busy: busy,
            onStage: onStage,
            onUnstage: onUnstage,
            onDiscard: onDiscard,
            canStage: canStage,
            canUnstage: canUnstage,
            canDiscard: canDiscard,
          ),
        ],
      ),
    );
  }
}

/// The headers read "Staged" in English. That word alone also reports that a
/// file was staged, so other languages translate the longer form.
String _sectionTitle(BuildContext context, String label) {
  final source = label == 'Changes' ? label : '$label changes';
  final translated = context.tr(source);
  return translated == source ? context.tr(label) : translated;
}

class const _GitDiffMessage({required final String message})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(AleraTokens.space16),
        child: Text(
          context.tr(message),
          textAlign: .center,
          style: Theme.of(context).textTheme.bodySmall
              ?.copyWith(color: AleraTokens.foregroundMuted),
        ),
      ),
    );
  }
}

extension _WorkspaceGitDiffPanelGrouping on _WorkspaceGitDiffPanelState {
  void _toggleSectionCollapsed(String key) {
    _setPanelState(() {
      if (!_collapsedSections.add(key)) {
        _collapsedSections.remove(key);
      }
    });
  }

  void _toggleTreeNodeCollapsed(String key) {
    _setPanelState(() {
      if (!_collapsedTreeNodes.add(key)) {
        _collapsedTreeNodes.remove(key);
      }
    });
  }

  bool _allVisibleNodesCollapsed(WorkspaceSourceControlState? state) {
    final keys = _visibleCollapsibleKeys(state);
    return keys.isNotEmpty &&
        keys.every(
          (key) =>
              _collapsedSections.contains(key) ||
              _collapsedTreeNodes.contains(key),
        );
  }

  void _toggleAllVisibleNodes(WorkspaceSourceControlState? state) {
    final keys = _visibleCollapsibleKeys(state);
    if (keys.isEmpty) {
      return;
    }
    _setPanelState(() {
      final allCollapsed = keys.every(
        (key) =>
            _collapsedSections.contains(key) ||
            _collapsedTreeNodes.contains(key),
      );
      for (final key in keys) {
        if (key.startsWith('section:')) {
          if (allCollapsed) {
            _collapsedSections.remove(key);
          } else {
            _collapsedSections.add(key);
          }
        } else {
          if (allCollapsed) {
            _collapsedTreeNodes.remove(key);
          } else {
            _collapsedTreeNodes.add(key);
          }
        }
      }
    });
  }
}
