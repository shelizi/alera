part of 'workspace_explorer.dart';

class const _ExplorerToolbar({
  required final String title,
  required final WorkspaceExplorerMode mode,
  required final bool showHiddenFiles,
  required final bool showHiddenToggle,
  required final bool loading,
  required final VoidCallback onRefresh,
  required final VoidCallback onCollapseAll,
  required final VoidCallback onToggleMode,
  required final VoidCallback onToggleHiddenFiles,
  required final VoidCallback onSaveAll,
  required final VoidCallback onNewFile,
  required final VoidCallback onNewFolder,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return SizedBox(
      height: AleraTokens.sidebarHeaderHeight,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space8),
        child: Row(
          children: <Widget>[
            Expanded(
              child: Text(
                context.tr(title),
                maxLines: 1,
                overflow: .ellipsis,
                style: Theme.of(context).textTheme.titleSmall,
              ),
            ),
            AleraIconButton(
              tooltip: 'New file',
              icon: AleraIcons.newFile,
              onPressed: onNewFile,
            ),
            const SizedBox(width: AleraTokens.space2),
            AleraIconButton(
              tooltip: 'New folder',
              icon: AleraIcons.newFolder,
              onPressed: onNewFolder,
            ),
            const SizedBox(width: AleraTokens.space2),
            AleraIconButton(
              tooltip: 'Save all files',
              icon: AleraIcons.save,
              onPressed: onSaveAll,
            ),
            const SizedBox(width: AleraTokens.space2),
            AleraIconButton(
              tooltip: mode == WorkspaceExplorerMode.hideIgnored
                  ? 'Show ignored files'
                  : 'Hide ignored files',
              icon: mode == WorkspaceExplorerMode.hideIgnored
                  ? AleraIcons.hidden
                  : AleraIcons.visible,
              onPressed: onToggleMode,
            ),
            if (showHiddenToggle) ...<Widget>[
              const SizedBox(width: AleraTokens.space2),
              AleraIconButton(
                tooltip: showHiddenFiles
                    ? 'Hide hidden items'
                    : 'Show hidden items',
                icon: showHiddenFiles ? AleraIcons.visible : AleraIcons.hidden,
                onPressed: onToggleHiddenFiles,
              ),
            ],
            const SizedBox(width: AleraTokens.space2),
            AleraIconButton(
              tooltip: 'Collapse All',
              icon: AleraIcons.collapseAll,
              onPressed: onCollapseAll,
            ),
            const SizedBox(width: AleraTokens.space2),
            AleraIconButton(
              tooltip: 'Refresh',
              icon: loading ? AleraIcons.loading : AleraIcons.refresh,
              onPressed: loading ? null : onRefresh,
            ),
          ],
        ),
      ),
    );
  }
}

class const _ExplorerRow({
  super.key,
  required final String name,
  required final String filterQuery,
  required final native.WorkspaceFileEntry? entry,
  required final bool expanded,
  required final bool selected,
  required final bool sourceControlRoot,
  required final VoidCallback onTap,
  final bool filterResult = false,
  final double leadingPadding = 0,
  final Future<DateTime?> Function()? loadModified,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final color = selected
        ? AleraTokens.foreground
        : AleraTokens.foregroundMuted;
    final fileName = filterResult
        ? p.posix.basename(name.replaceAll('\\', '/'))
        : name;
    final showRelativePath = filterResult && fileName != name;
    final labelStyle = Theme.of(context).textTheme.bodySmall?.copyWith(
      color: entry?.isProtected ?? false ? AleraTokens.foregroundFaint : color,
    );
    return MouseRegion(
      cursor: SystemMouseCursors.click,
      child: GestureDetector(
        behavior: .translucent,
        onTap: onTap,
        child: DecoratedBox(
          decoration: BoxDecoration(
            color: selected ? AleraTokens.surfaceElevated : Colors.transparent,
          ),
          child: Padding(
            padding: EdgeInsets.only(
              left: leadingPadding,
              right: AleraTokens.space8,
            ),
            child: Row(
              children: <Widget>[
                AleraFileIcon(
                  pathOrName: entry?.name ?? name,
                  kind: _iconKindFor(entry),
                  isExpanded: expanded,
                  size: 15,
                  fallbackColor: color,
                ),
                const SizedBox(width: AleraTokens.space6),
                Expanded(
                  child: _wrapTooltip(
                    message: _tooltipMessage(context),
                    child: filterResult
                        ? Column(
                            mainAxisSize: MainAxisSize.min,
                            mainAxisAlignment: MainAxisAlignment.center,
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: <Widget>[
                              AleraSearchHighlightedText(
                                text: fileName,
                                query: filterQuery,
                                fuzzy: true,
                                maxLines: 2,
                                overflow: .ellipsis,
                                style: labelStyle?.copyWith(
                                  fontWeight: FontWeight.w600,
                                ),
                              ),
                              if (showRelativePath) ...<Widget>[
                                const SizedBox(height: AleraTokens.space2),
                                AleraSearchHighlightedText(
                                  text: name,
                                  query: filterQuery,
                                  fuzzy: true,
                                  maxLines: 1,
                                  overflow: .ellipsis,
                                  style: Theme.of(context).textTheme.labelSmall
                                      ?.copyWith(
                                        color: AleraTokens.foregroundFaint,
                                      ),
                                ),
                              ],
                            ],
                          )
                        : AleraSearchHighlightedText(
                            text: name,
                            query: filterQuery,
                            fuzzy: true,
                            maxLines: 1,
                            overflow: .ellipsis,
                            style: labelStyle,
                          ),
                  ),
                ),
                if (entry?.gitStatus case final status?)
                  Padding(
                    padding: const EdgeInsets.only(left: AleraTokens.space8),
                    child: _GitStatusIndicator(status: status),
                  ),
                if (sourceControlRoot)
                  Padding(
                    padding: const EdgeInsets.only(left: AleraTokens.space8),
                    child: Tooltip(
                      message: context.tr('Source control root'),
                      child: const Icon(
                        AleraIcons.gitBranch,
                        size: 14,
                        color: AleraTokens.foregroundMuted,
                      ),
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  String _tooltipMessage(BuildContext context) {
    final file = entry;
    if (file == null || file.kind != native.WorkspaceFileKind.file) {
      return name;
    }
    final millis = file.modifiedMillis.toInt();
    if (millis == 0) return name;
    final modified = DateTime.fromMillisecondsSinceEpoch(millis);
    return _withModifiedTime(context, name, modified);
  }

  Widget _wrapTooltip({required String message, required Widget child}) {
    final load = loadModified;
    if (load == null) return Tooltip(message: message, child: child);
    return _ExplorerFileTooltip(
      message: message,
      loadModified: load,
      child: child,
    );
  }

  AleraFileIconKind _iconKindFor(native.WorkspaceFileEntry? entry) {
    if (entry == null) {
      return AleraFileIconKind.generic;
    }
    if (entry.isSymlink) {
      return AleraFileIconKind.symlink;
    }
    return switch (entry.kind.name) {
      'directory' => AleraFileIconKind.folder,
      'file' => AleraFileIconKind.file,
      'symlink' => AleraFileIconKind.symlink,
      'other' => AleraFileIconKind.generic,
      _ => AleraFileIconKind.generic,
    };
  }
}

String _withModifiedTime(BuildContext context, String name, DateTime modified) {
  final timestamp = modified.toLocal().toString().split('.').first;
  return "$name\n${context.tr('Last Modified')}: $timestamp";
}

class const _ExplorerFileTooltip({
  required final String message,
  required final Future<DateTime?> Function() loadModified,
  required final Widget child,
}) extends StatefulWidget {
  @override
  State<_ExplorerFileTooltip> createState() => _ExplorerFileTooltipState();
}

class _ExplorerFileTooltipState extends State<_ExplorerFileTooltip> {
  DateTime? _modified;
  int _generation = 0;

  Future<void> _load() async {
    final generation = ++_generation;
    final modified = await widget.loadModified();
    if (!mounted || generation != _generation) return;
    setState(() => _modified = modified);
  }

  void _clear() {
    _generation++;
    if (_modified != null) setState(() => _modified = null);
  }

  @override
  Widget build(BuildContext context) {
    final modified = _modified;
    return MouseRegion(
      onEnter: (_) => unawaited(_load()),
      onExit: (_) => _clear(),
      child: Tooltip(
        message: modified == null
            ? widget.message
            : _withModifiedTime(context, widget.message, modified),
        child: widget.child,
      ),
    );
  }
}

class const _GitStatusIndicator({
  required final native.WorkspaceFileGitStatus status,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final (label, color) = switch (status) {
      native.WorkspaceFileGitStatus.untracked => ('U', AleraTokens.success),
      native.WorkspaceFileGitStatus.added => ('A', AleraTokens.success),
      native.WorkspaceFileGitStatus.modified => ('M', AleraTokens.warning),
    };
    return Text(
      label,
      style: Theme.of(context).textTheme.labelSmall?.copyWith(color: color),
    );
  }
}

class const _ExplorerNameDialog({
  required final String title,
  required final String label,
  required final String initialValue,
}) extends StatefulWidget {
  @override
  State<_ExplorerNameDialog> createState() => _ExplorerNameDialogState();
}

class _ExplorerNameDialogState extends State<_ExplorerNameDialog> {
  late final TextEditingController _controller;

  @override
  void initState() {
    super.initState();
    _controller = TextEditingController(text: widget.initialValue);
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: Text(context.tr(widget.title)),
      content: AleraTextField(
        controller: _controller,
        labelText: widget.label,
        autofocus: true,
        onSubmitted: (value) => Navigator.of(context).pop(value),
      ),
      actions: <Widget>[
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: Text(context.tr('Cancel')),
        ),
        FilledButton(
          onPressed: () => Navigator.of(context).pop(_controller.text),
          child: Text(context.tr('Create')),
        ),
      ],
    );
  }
}

class const _ExplorerMenuDelegate({
  required final String fileManagerLabel,
  required final bool canOpenInAlera,
  required final bool canFocusSourceControlFolders,
  required final bool Function(tree.VisibleNode node)
  isFocusedSourceControlRoot,
  required final ExternalEditorSpec? externalEditor,
  required final List<ExternalEditorSpec> installedExternalEditors,
  required final ValueChanged<ExternalEditorKind> onExternalEditorPicked,
  required final VoidCallback onMenuOpening,
  required final Future<void> Function(
    BuildContext context,
    tree.VisibleNode node,
    _ExplorerAction action,
  )
  onAction,
}) extends tree.ContextMenuDelegate {
  @override
  List<tree.NodeAction> actionsFor(tree.VisibleNode node) =>
      const <tree.NodeAction>[];

  @override
  Widget wrapWithMenu(
    BuildContext context,
    Widget child,
    tree.VisibleNode node,
  ) => _wrapEntryMenu(
    context,
    child,
    nodeType: node.type,
    isFocusedRoot: () => isFocusedSourceControlRoot(node),
    onEntryAction: (menuContext, action) => onAction(menuContext, node, action),
  );

  /// Quick-open filter results are not tree nodes. Reuse the exact same menu
  /// entries and item handling instead of maintaining a second context menu.
  Widget wrapFilteredFileWithMenu(
    BuildContext context,
    Widget child, {
    required VoidCallback onMenuOpeningForFile,
    required Future<void> Function(BuildContext, _ExplorerAction) onEntryAction,
  }) => _wrapEntryMenu(
    context,
    child,
    nodeType: tree.NodeType.file,
    isFocusedRoot: () => false,
    onBeforeOpen: onMenuOpeningForFile,
    onEntryAction: onEntryAction,
  );

  /// Search results and tree nodes must expose precisely the same actions,
  /// including folder-specific operations and focused source control roots.
  Widget wrapFilteredEntryWithMenu(
    BuildContext context,
    Widget child, {
    required native.WorkspaceFileEntry entry,
    required bool isFocusedRoot,
    required VoidCallback onMenuOpeningForEntry,
    required Future<void> Function(BuildContext, _ExplorerAction) onEntryAction,
  }) => _wrapEntryMenu(
    context,
    child,
    nodeType: _isDirectoryEntry(entry)
        ? tree.NodeType.folder
        : tree.NodeType.file,
    isFocusedRoot: () => isFocusedRoot,
    onBeforeOpen: onMenuOpeningForEntry,
    onEntryAction: onEntryAction,
  );

  Widget _wrapEntryMenu(
    BuildContext context,
    Widget child, {
    required tree.NodeType nodeType,
    required bool Function() isFocusedRoot,
    required Future<void> Function(BuildContext, _ExplorerAction) onEntryAction,
    VoidCallback? onBeforeOpen,
  }) {
    Future<void> showMenuAt(Offset position) async {
      onMenuOpening();
      onBeforeOpen?.call();
      final selected = await showMenu<_ExplorerAction>(
        context: context,
        position: .fromLTRB(position.dx, position.dy, position.dx, position.dy),
        items: <PopupMenuEntry<_ExplorerAction>>[
          const AleraDropdownEntry<_ExplorerAction>(
            value: .newFile,
            label: 'New file',
            leading: Icon(AleraIcons.newFile, size: 16),
          ),
          const AleraDropdownEntry<_ExplorerAction>(
            value: .newFolder,
            label: 'New folder',
            leading: Icon(AleraIcons.newFolder, size: 16),
          ),
          const AleraDropdownEntry<_ExplorerAction>(
            value: .copy,
            label: 'Copy',
            leading: Icon(AleraIcons.copy, size: 16),
          ),
          const AleraDropdownEntry<_ExplorerAction>(
            value: .cut,
            label: 'Cut',
            leading: Icon(AleraIcons.cut, size: 16),
          ),
          const AleraDropdownEntry<_ExplorerAction>(
            value: .paste,
            label: 'Paste',
            leading: Icon(AleraIcons.paste, size: 16),
          ),
          const AleraDropdownEntry<_ExplorerAction>(
            value: .copyPath,
            label: 'Copy path',
            leading: Icon(AleraIcons.copy, size: 16),
          ),
          const AleraDropdownEntry<_ExplorerAction>(
            value: .copyRelativePath,
            label: 'Copy relative path',
            leading: Icon(AleraIcons.copy, size: 16),
          ),
          const AleraDropdownEntry<_ExplorerAction>(
            value: .duplicate,
            label: 'Duplicate',
            leading: Icon(AleraIcons.duplicate, size: 16),
          ),
          AleraDropdownEntry<_ExplorerAction>(
            value: .reveal,
            label: 'Reveal in $fileManagerLabel',
            leading: const Icon(AleraIcons.external, size: 16),
          ),
          if (nodeType == tree.NodeType.file)
            const AleraDropdownEntry<_ExplorerAction>(
              value: .openWithDefaultApplication,
              label: 'Open with Default Application',
              leading: Icon(AleraIcons.external, size: 16),
            ),
          if (externalEditor case final editor?)
            AleraDropdownSubmenuEntry<_ExplorerAction, ExternalEditorKind>(
              primaryValue: .openExternally,
              label: 'Open in ${editor.shortName}',
              leading: const Icon(AleraIcons.external, size: 16),
              childResult: (_) => .openExternally,
              onChildResult: onExternalEditorPicked,
              children: externalEditorMenuChildren(
                resolved: editor,
                installed: installedExternalEditors,
              ),
            ),
          if (canOpenInAlera && nodeType == tree.NodeType.file)
            const AleraDropdownEntry<_ExplorerAction>(
              value: .openInAlera,
              label: 'Open in Alera',
              leading: Icon(AleraIcons.edit, size: 16),
            ),
          if (nodeType ==
              tree.NodeType.file) ...<PopupMenuEntry<_ExplorerAction>>[
            const PopupMenuDivider(height: AleraTokens.space8),
            const AleraDropdownEntry<_ExplorerAction>(
              value: .viewFileHistory,
              label: 'View File History',
              leading: Icon(AleraIcons.gitGraph, size: 16),
            ),
            const AleraDropdownEntry<_ExplorerAction>(
              value: .compareLatestGitRevision,
              label: 'Compare With Latest Git Revision',
              leading: Icon(AleraIcons.diff, size: 16),
            ),
            const AleraDropdownEntry<_ExplorerAction>(
              value: .compareGitBranch,
              label: 'Compare With Branch...',
              leading: Icon(AleraIcons.gitBranch, size: 16),
            ),
          ],
          const PopupMenuDivider(height: AleraTokens.space8),
          const AleraDropdownEntry<_ExplorerAction>(
            value: .rename,
            label: 'Rename',
            leading: Icon(AleraIcons.edit, size: 16),
          ),
          if (canFocusSourceControlFolders &&
              nodeType ==
                  tree.NodeType.folder) ...<PopupMenuEntry<_ExplorerAction>>[
            const PopupMenuDivider(height: AleraTokens.space8),
            if (isFocusedRoot())
              const AleraDropdownEntry<_ExplorerAction>(
                value: .clearSourceControlRoot,
                label: 'Clear Source Control Root',
                leading: Icon(AleraIcons.close, size: 16),
              )
            else
              const AleraDropdownEntry<_ExplorerAction>(
                value: .focusSourceControlRoot,
                label: 'Use As Source Control Root',
                leading: Icon(AleraIcons.gitBranch, size: 16),
              ),
          ],
          const PopupMenuDivider(height: AleraTokens.space8),
          const AleraDropdownEntry<_ExplorerAction>(
            value: .collapse,
            label: 'Collapse folder',
            leading: Icon(AleraIcons.chevronRight, size: 16),
          ),
          const AleraDropdownEntry<_ExplorerAction>(
            value: .refresh,
            label: 'Refresh',
            leading: Icon(AleraIcons.refresh, size: 16),
          ),
          const PopupMenuDivider(height: AleraTokens.space8),
          const AleraDropdownEntry<_ExplorerAction>(
            value: .delete,
            label: 'Delete',
            leading: Icon(AleraIcons.delete, size: 16),
          ),
        ],
      );
      if (selected != null && context.mounted) {
        await onEntryAction(context, selected);
      }
    }

    return GestureDetector(
      behavior: .translucent,
      onSecondaryTapDown: (details) => showMenuAt(details.globalPosition),
      onLongPressStart: (details) => showMenuAt(details.globalPosition),
      child: child,
    );
  }
}

class const _ExplorerBackgroundMenu({
  required final Widget child,
  required final bool Function() shouldSuppress,
  required final Future<void> Function(
    BuildContext context,
    _ExplorerAction action,
  )
  onAction,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    Future<void> showBackgroundMenu(Offset position) async {
      if (shouldSuppress()) {
        return;
      }
      final selected = await showMenu<_ExplorerAction>(
        context: context,
        position: .fromLTRB(position.dx, position.dy, position.dx, position.dy),
        items: const <PopupMenuEntry<_ExplorerAction>>[
          AleraDropdownEntry<_ExplorerAction>(
            value: .newFile,
            label: 'New file',
            leading: Icon(AleraIcons.newFile, size: 16),
          ),
          AleraDropdownEntry<_ExplorerAction>(
            value: .newFolder,
            label: 'New folder',
            leading: Icon(AleraIcons.newFolder, size: 16),
          ),
          AleraDropdownEntry<_ExplorerAction>(
            value: .paste,
            label: 'Paste',
            leading: Icon(AleraIcons.paste, size: 16),
          ),
        ],
      );
      if (selected != null && context.mounted) {
        await onAction(context, selected);
      }
    }

    return Listener(
      behavior: .opaque,
      onPointerDown: (event) {
        if (event.buttons != kSecondaryMouseButton) {
          return;
        }
        unawaited(
          Future<void>.delayed(.zero, () {
            if (context.mounted) {
              return showBackgroundMenu(event.position);
            }
          }),
        );
      },
      child: child,
    );
  }
}

class const _ExplorerClipboard(
  final List<String> relativePaths,
  final bool cut, {
  final int? systemSequenceNumber,
});

class const _ExplorerDragData({
  required final List<String> relativePaths,
  required final List<String> absolutePaths,
}) implements TerminalPathDragPayload {
  @override
  Iterable<String> get paths => absolutePaths;
}

enum _ExplorerAction {
  collapse,
  newFile,
  newFolder,
  rename,
  copy,
  cut,
  paste,
  copyPath,
  copyRelativePath,
  duplicate,
  reveal,
  openWithDefaultApplication,
  openExternally,
  openInAlera,
  viewFileHistory,
  compareLatestGitRevision,
  compareGitBranch,
  delete,
  refresh,
  focusSourceControlRoot,
  clearSourceControlRoot,
}
