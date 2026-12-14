part of 'workspace_git_diff_panel.dart';

class const _GitDiffTree({
  required final String workspacePath,
  required final String filterQuery,
  required final GitChangeArea area,
  required final List<GitChangeTreeRow> rows,
  required final bool busy,
  required final Set<String> collapsedTreeNodes,
  required final Set<String> expandedSubmodules,
  required final Set<String> selectedChangeIds,
  required final List<GitSourceFileItem> visibleItems,
  required final void Function(String id, bool contextMenu) onSelectDirectory,
  required final Future<void> Function(String id, bool cut) onCopyOrCut,
  required final Future<void> Function(String id) onPasteInto,
  required final VoidCallback onNativeDragStarted,
  required final void Function(String id, DragUpdateDetails details)
  onNativeDragUpdate,
  required final GlobalKey Function(String id) dropKeyForId,
  required final List<GitChangeEntry> selectedEntries,
  required final void Function(GitChangeEntry entry, bool contextMenu)
  onSelectEntry,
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
  final bool showAreaMarker = false,
  final bool unified = false,
  final ValueChanged<String?>? onStagePath,
  final ValueChanged<String?>? onUnstagePath,
  final ValueChanged<String?>? onDiscardPath,
}) extends StatefulWidget {
  @override
  State<_GitDiffTree> createState() => _GitDiffTreeState();
}

class _GitDiffTreeState extends State<_GitDiffTree> {
  @override
  Widget build(BuildContext context) {
    final rows = widget.rows.isEmpty ? _fallbackRows() : widget.rows;
    final directoryCapabilities = _directoryCapabilities(rows);
    final visible = _visibleRows(rows).toList(growable: false);
    // Lazy rows keep large trees from inflating thousands of widgets at once.
    return SliverList.builder(
      itemCount: visible.length,
      itemBuilder: (context, index) {
        final children = _buildRows(visible[index], directoryCapabilities);
        if (children.length == 1) {
          return children.single;
        }
        return Column(
          crossAxisAlignment: .stretch,
          mainAxisSize: .min,
          children: children,
        );
      },
    );
  }

  Map<String, _GitDirectoryCapabilities> _directoryCapabilities(
    List<GitChangeTreeRow> rows,
  ) {
    final result = <String, _GitDirectoryCapabilities>{};
    for (final row in rows) {
      final entry = row.entry;
      if (entry == null) {
        continue;
      }
      final parts = entry.path
          .split('/')
          .where((part) => part.isNotEmpty)
          .toList(growable: false);
      var directoryPath = '';
      for (var index = 0; index < parts.length - 1; index += 1) {
        directoryPath = directoryPath.isEmpty
            ? parts[index]
            : '$directoryPath/${parts[index]}';
        result
            .putIfAbsent(directoryPath, _GitDirectoryCapabilities.new)
            .include(entry);
      }
    }
    return result;
  }

  Iterable<GitChangeTreeRow> _visibleRows(List<GitChangeTreeRow> rows) sync* {
    int? collapsedDepth;
    for (final row in rows) {
      final hiddenDepth = collapsedDepth;
      if (hiddenDepth != null) {
        if (row.depth > hiddenDepth) {
          continue;
        }
        collapsedDepth = null;
      }
      yield row;
      if (row.kind == GitChangeTreeRowKind.directory &&
          widget.collapsedTreeNodes.contains(_treeNodeKey(row.path))) {
        collapsedDepth = row.depth;
      }
    }
  }

  List<Widget> _buildRows(
    GitChangeTreeRow row,
    Map<String, _GitDirectoryCapabilities> directoryCapabilities,
  ) {
    if (row.entry case final entry?) {
      final expanded = widget.expandedSubmodules.contains(entry.id);
      return <Widget>[
        _GitDiffFileRow(
          canOpenBeside: widget.canOpenBeside,
          entry: entry,
          dropKey: widget.dropKeyForId(entry.id),
          dragAbsolutePaths:
              gitSourceSelectedPaths(
                    visible: widget.visibleItems,
                    selectedIds: widget.selectedChangeIds,
                    clickedId: entry.id,
                  )
                  .map(
                    (path) =>
                        _terminalPathForGitEntry(widget.workspacePath, path),
                  )
                  .toList(growable: false),
          onNativeDragStarted: widget.onNativeDragStarted,
          onNativeDragUpdate: (details) =>
              widget.onNativeDragUpdate(entry.id, details),
          onCopyFiles: () => unawaited(widget.onCopyOrCut(entry.id, false)),
          onCutFiles: () => unawaited(widget.onCopyOrCut(entry.id, true)),
          onPasteFiles: () => unawaited(widget.onPasteInto(entry.id)),
          filterQuery: widget.filterQuery,
          absolutePath: _terminalPathForGitEntry(
            widget.workspacePath,
            entry.path,
          ),
          depth: row.depth,
          busy: widget.busy,
          selected: widget.selectedChangeIds.contains(entry.id),
          selectionCount: widget.selectedEntries.length,
          selectionCanStage: widget.selectedEntries.any(
            (candidate) => candidate.canStageFromParent,
          ),
          selectionCanUnstage: widget.selectedEntries.any(
            (candidate) => candidate.canUnstageFromParent,
          ),
          selectionCanDiscard: widget.selectedEntries.any(
            (candidate) => candidate.canDiscardFromParent,
          ),
          onSelect: (contextMenu) => widget.onSelectEntry(entry, contextMenu),
          onOpenFile: widget.onOpenFile == null
              ? null
              : () => widget.onOpenFile!(entry.path),
          onOpenWithDefaultApplication:
              widget.onOpenWithDefaultApplication == null
              ? null
              : () => widget.onOpenWithDefaultApplication!(entry.path),
          onOpenExternally: widget.onOpenExternally == null
              ? null
              : (kind) => widget.onOpenExternally!(entry.path, kind),
          externalEditor: widget.externalEditor,
          installedExternalEditors: widget.installedExternalEditors,
          onRevealInExplorer: () => widget.onRevealInExplorer(entry.path),
          onViewFileHistory: () => widget.onViewFileHistory(entry.path),
          onCompareLatestGitRevision: () =>
              widget.onCompareLatestGitRevision(entry.path),
          onCompareGitBranch: () => widget.onCompareGitBranch(entry.path),
          onAddToGitIgnore: () =>
              widget.onAddToGitIgnore(entry.path, isDirectory: false),
          onStage: widget.onStage,
          onUnstage: widget.onUnstage,
          onDiscard: widget.onDiscard,
          showAreaMarker: widget.showAreaMarker,
          submoduleExpanded: expanded,
          onToggleSubmodule: () => widget.onToggleSubmodule(entry),
          onTap: entry.isSubmoduleWorktreeOnly
              ? () => widget.onToggleSubmodule(entry)
              : () => unawaited(
                  widget.onOpenGitDiff(
                    relativePath: entry.path,
                    area: entry.area,
                    scope: .file,
                    preview: true,
                  ),
                ),
        ),
        if (entry.isExpandableSubmodule && expanded)
          _SubmoduleChanges(
            workspacePath: widget.workspacePath,
            filterQuery: widget.filterQuery,
            entry: entry,
            depth: row.depth + 1,
            busy: widget.busy,
            onOpenGitDiff: widget.onOpenGitDiff,
            canOpenBeside: widget.canOpenBeside,
            onOpenFile: widget.onOpenFile,
            onOpenWithDefaultApplication: widget.onOpenWithDefaultApplication,
            onOpenExternally: widget.onOpenExternally,
            externalEditor: widget.externalEditor,
            installedExternalEditors: widget.installedExternalEditors,
            onRevealInExplorer: widget.onRevealInExplorer,
          ),
      ];
    }
    final collapsed = widget.collapsedTreeNodes.contains(
      _treeNodeKey(row.path),
    );
    final capabilities = directoryCapabilities[row.path];
    final directoryId = _treeNodeKey(row.path);
    return <Widget>[
      _GitDiffDirectoryRow(
        row: row,
        dropKey: widget.dropKeyForId(directoryId),
        selected: widget.selectedChangeIds.contains(directoryId),
        onSelect: (contextMenu) =>
            widget.onSelectDirectory(directoryId, contextMenu),
        dragAbsolutePaths:
            gitSourceSelectedPaths(
                  visible: widget.visibleItems,
                  selectedIds: widget.selectedChangeIds,
                  clickedId: directoryId,
                )
                .map(
                  (path) =>
                      _terminalPathForGitEntry(widget.workspacePath, path),
                )
                .toList(growable: false),
        onNativeDragStarted: widget.onNativeDragStarted,
        onNativeDragUpdate: (details) =>
            widget.onNativeDragUpdate(directoryId, details),
        onCopyFiles: () => unawaited(widget.onCopyOrCut(directoryId, false)),
        onCutFiles: () => unawaited(widget.onCopyOrCut(directoryId, true)),
        onPasteFiles: () => unawaited(widget.onPasteInto(directoryId)),
        filterQuery: widget.filterQuery,
        absolutePath: _terminalPathForGitEntry(widget.workspacePath, row.path),
        busy: widget.busy,
        collapsed: collapsed,
        canStage: capabilities?.canStage ?? false,
        canUnstage: capabilities?.canUnstage ?? false,
        canDiscard: capabilities?.canDiscard ?? false,
        onTap: () => widget.onToggleTreeNode(_treeNodeKey(row.path)),
        onOpenFile: null,
        onRevealInExplorer: () => widget.onRevealInExplorer(row.path),
        onAddToGitIgnore: () =>
            widget.onAddToGitIgnore(row.path, isDirectory: true),
        onStage: () {
          if (widget.unified) {
            widget.onStagePath?.call(row.path);
            return;
          }
          widget.onStageArea(widget.area, row.path);
        },
        onUnstage: () {
          if (widget.unified) {
            widget.onUnstagePath?.call(row.path);
            return;
          }
          widget.onUnstageArea(widget.area, row.path);
        },
        onDiscard: () {
          if (widget.unified) {
            widget.onDiscardPath?.call(row.path);
            return;
          }
          widget.onDiscardArea(widget.area, row.path);
        },
      ),
    ];
  }

  List<GitChangeTreeRow> _fallbackRows() {
    return const <GitChangeTreeRow>[];
  }

  String _treeNodeKey(String path) {
    final areaKey = widget.unified ? 'unified' : widget.area.key;
    return 'folder:$areaKey:$path';
  }
}

class _GitDirectoryCapabilities {
  bool canStage = false;
  bool canUnstage = false;
  bool canDiscard = false;

  void include(GitChangeEntry entry) {
    canStage = canStage || entry.canStageFromParent;
    canUnstage = canUnstage || entry.canUnstageFromParent;
    canDiscard = canDiscard || entry.canDiscardFromParent;
  }
}

class const _GitDiffDirectoryRow({
  required final GitChangeTreeRow row,
  required final String filterQuery,
  required final String absolutePath,
  required final GlobalKey dropKey,
  required final bool selected,
  required final ValueChanged<bool> onSelect,
  required final List<String> dragAbsolutePaths,
  required final VoidCallback onNativeDragStarted,
  required final DragUpdateCallback onNativeDragUpdate,
  required final VoidCallback onCopyFiles,
  required final VoidCallback onCutFiles,
  required final VoidCallback onPasteFiles,
  required final bool busy,
  required final bool collapsed,
  required final bool canStage,
  required final bool canUnstage,
  required final bool canDiscard,
  required final VoidCallback onTap,
  final VoidCallback? onOpenFile,
  required final VoidCallback onRevealInExplorer,
  required final VoidCallback onAddToGitIgnore,
  required final VoidCallback onStage,
  required final VoidCallback onUnstage,
  required final VoidCallback onDiscard,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return _GitDiffBaseRow(
      dropKey: dropKey,
      depth: row.depth,
      selected: selected,
      onTap: () => onSelect(false),
      onSecondaryTapDown: (details) {
        onSelect(true);
        unawaited(_openMenu(context, details.globalPosition));
      },
      onLongPressStart: (details) {
        onSelect(true);
        unawaited(_openMenu(context, details.globalPosition));
      },
      child: Row(
        children: <Widget>[
          GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: onTap,
            child: Icon(
              collapsed ? AleraIcons.chevronRight : AleraIcons.chevronDown,
              size: 14,
              color: AleraTokens.foregroundMuted,
            ),
          ),
          const SizedBox(width: AleraTokens.space2),
          Expanded(
            child: _GitPathDragRegion(
              absolutePath: absolutePath,
              label: row.name,
              isDirectory: true,
              dragAbsolutePaths: dragAbsolutePaths,
              onNativeDragStarted: onNativeDragStarted,
              onNativeDragUpdate: onNativeDragUpdate,
              child: Row(
                children: <Widget>[
                  AleraFileIcon(
                    pathOrName: row.name,
                    kind: .folder,
                    isExpanded: !collapsed,
                    size: 15,
                  ),
                  const SizedBox(width: AleraTokens.space6),
                  Expanded(
                    child: AleraSearchHighlightedText(
                      text: row.name,
                      query: filterQuery,
                      fuzzy: true,
                      maxLines: 1,
                      overflow: .ellipsis,
                      style: Theme.of(context).textTheme.bodySmall
                          ?.copyWith(color: AleraTokens.foregroundMuted),
                    ),
                  ),
                ],
              ),
            ),
          ),
          Text(
            '${row.fileCount}',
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

  Future<void> _openMenu(BuildContext context, Offset position) {
    return _showGitChangeContextMenu(
      context,
      position,
      canOpenFile: onOpenFile != null,
      onCopyFiles: onCopyFiles,
      onCutFiles: onCutFiles,
      onPasteFiles: onPasteFiles,
      onCopyPath: () =>
          unawaited(Clipboard.setData(ClipboardData(text: row.path))),
      canStage: canStage,
      canUnstage: canUnstage,
      canDiscard: canDiscard,
      busy: busy,
      onOpenFile: onOpenFile,
      onOpenWithDefaultApplication: null,
      externalEditor: null,
      installedExternalEditors: const <ExternalEditorSpec>[],
      onOpenExternally: null,
      onRevealInExplorer: onRevealInExplorer,
      onViewFileHistory: null,
      onCompareLatestGitRevision: null,
      onCompareGitBranch: null,
      onAddToGitIgnore: onAddToGitIgnore,
      onStage: onStage,
      onUnstage: onUnstage,
      onDiscard: onDiscard,
    );
  }
}

class const _GitDiffFileRow({
  required final GitChangeEntry entry,
  final bool canOpenBeside = false,
  required final String filterQuery,
  required final String absolutePath,
  final GlobalKey? dropKey,
  final List<String>? dragAbsolutePaths,
  final VoidCallback? onNativeDragStarted,
  final DragUpdateCallback? onNativeDragUpdate,
  final VoidCallback? onCopyFiles,
  final VoidCallback? onCutFiles,
  final VoidCallback? onPasteFiles,
  required final int depth,
  required final VoidCallback onTap,
  required final bool busy,
  final bool selected = false,
  final int selectionCount = 0,
  final bool selectionCanStage = false,
  final bool selectionCanUnstage = false,
  final bool selectionCanDiscard = false,
  final ValueChanged<bool>? onSelect,
  final VoidCallback? onOpenFile,
  final VoidCallback? onOpenWithDefaultApplication,
  final VoidCallback? onAddToGitIgnore,
  final ValueChanged<ExternalEditorKind>? onOpenExternally,
  required final ExternalEditorSpec? externalEditor,
  required final List<ExternalEditorSpec> installedExternalEditors,
  required final VoidCallback onRevealInExplorer,
  final VoidCallback? onViewFileHistory,
  final VoidCallback? onCompareLatestGitRevision,
  final VoidCallback? onCompareGitBranch,
  required final ValueChanged<GitChangeEntry> onStage,
  required final ValueChanged<GitChangeEntry> onUnstage,
  required final ValueChanged<GitChangeEntry> onDiscard,
  final bool showRelativePath = false,
  final bool showAreaMarker = false,
  final bool submoduleExpanded = false,
  final VoidCallback? onToggleSubmodule,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return _GitDiffBaseRow(
      dropKey: dropKey,
      depth: depth,
      selected: selected,
      onTap: () {
        final keyboard = HardwareKeyboard.instance;
        onSelect?.call(false);
        final beside =
            canOpenBeside &&
            !entry.isSubmoduleWorktreeOnly &&
            isOpenBesideModifierPressed(Theme.of(context).platform);
        if (beside ||
            (!keyboard.isShiftPressed &&
                !keyboard.isControlPressed &&
                !keyboard.isMetaPressed)) {
          onTap();
        }
      },
      onSecondaryTapDown: (details) {
        onSelect?.call(true);
        unawaited(_openMenu(context, details.globalPosition));
      },
      onLongPressStart: (details) {
        onSelect?.call(true);
        unawaited(_openMenu(context, details.globalPosition));
      },
      child: Row(
        children: <Widget>[
          if (entry.isExpandableSubmodule)
            GestureDetector(
              behavior: .opaque,
              onTap: onToggleSubmodule,
              child: Padding(
                padding: const EdgeInsets.only(right: AleraTokens.space2),
                child: Icon(
                  submoduleExpanded
                      ? AleraIcons.chevronDown
                      : AleraIcons.chevronRight,
                  size: 14,
                  color: AleraTokens.foregroundMuted,
                ),
              ),
            )
          else
            const SizedBox(width: 16),
          Expanded(
            child: _GitPathDragRegion(
              absolutePath: absolutePath,
              label: showRelativePath ? entry.path : entry.path.split('/').last,
              isDirectory: entry.submodule != null,
              dragAbsolutePaths: dragAbsolutePaths,
              onNativeDragStarted: onNativeDragStarted,
              onNativeDragUpdate: onNativeDragUpdate,
              child: Row(
                children: <Widget>[
                  AleraFileIcon(pathOrName: entry.path, kind: .file, size: 15),
                  const SizedBox(width: AleraTokens.space6),
                  Expanded(
                    child: AleraSearchHighlightedText(
                      text: showRelativePath
                          ? entry.path
                          : entry.path.split('/').last,
                      query: filterQuery,
                      fuzzy: true,
                      maxLines: 1,
                      overflow: .ellipsis,
                      style: Theme.of(context).textTheme.bodySmall
                          ?.copyWith(color: AleraTokens.foregroundMuted),
                    ),
                  ),
                ],
              ),
            ),
          ),
          if (entry.isSubmoduleWorktreeOnly)
            Tooltip(
              message: 'Manage inside submodule',
              child: Text(
                'Inside',
                style: Theme.of(context).textTheme.labelSmall
                    ?.copyWith(color: AleraTokens.foregroundFaint),
              ),
            ),
          if (entry.isSubmoduleWorktreeOnly)
            const SizedBox(width: AleraTokens.space4),
          _GitStatusLabel(
            status: entry.status,
            area: entry.area,
            showAreaMarker: showAreaMarker,
          ),
          const SizedBox(width: AleraTokens.space6),
          _LineStats(added: entry.added, removed: entry.removed),
          const SizedBox(width: AleraTokens.space4),
          _GitFileActions(
            entry: entry,
            busy: busy,
            canStage: selected && selectionCount > 1 ? selectionCanStage : null,
            canUnstage: selected && selectionCount > 1
                ? selectionCanUnstage
                : null,
            canDiscard: selected && selectionCount > 1
                ? selectionCanDiscard
                : null,
            onStage: onStage,
            onUnstage: onUnstage,
            onDiscard: onDiscard,
          ),
        ],
      ),
    );
  }

  Future<void> _openMenu(BuildContext context, Offset position) {
    final multiSelected = selected && selectionCount > 1;
    return _showGitChangeContextMenu(
      context,
      position,
      canOpenFile:
          onOpenFile != null && entry.status != GitChangeStatus.deleted,
      onCopyFiles: onCopyFiles,
      onCutFiles: onCutFiles,
      onPasteFiles: onPasteFiles,
      onCopyPath: () =>
          unawaited(Clipboard.setData(ClipboardData(text: entry.path))),
      canStage: multiSelected ? selectionCanStage : entry.canStageFromParent,
      canUnstage: multiSelected
          ? selectionCanUnstage
          : entry.canUnstageFromParent,
      canDiscard: multiSelected
          ? selectionCanDiscard
          : entry.canDiscardFromParent,
      selectionCount: multiSelected ? selectionCount : 1,
      busy: busy,
      onOpenFile: onOpenFile,
      onOpenWithDefaultApplication: entry.status != GitChangeStatus.deleted
          ? onOpenWithDefaultApplication
          : null,
      externalEditor:
          onOpenExternally != null && entry.status != GitChangeStatus.deleted
          ? externalEditor
          : null,
      installedExternalEditors: installedExternalEditors,
      onOpenExternally: onOpenExternally,
      onRevealInExplorer: onRevealInExplorer,
      onViewFileHistory: onViewFileHistory,
      onCompareLatestGitRevision: onCompareLatestGitRevision,
      onCompareGitBranch: onCompareGitBranch,
      onAddToGitIgnore: onAddToGitIgnore,
      onStage: () => onStage(entry),
      onUnstage: () => onUnstage(entry),
      onDiscard: () => onDiscard(entry),
    );
  }
}
