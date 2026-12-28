part of 'project_workbench_sidebar.dart';

class const _WorkspaceRow({
  required final Project project,
  required final String searchQuery,
  required final Workspace workspace,
  required final List<WorkspaceAgentRun> agentRuns,
  required final List<WorkspaceAgentRunGroup> agentRunGroups,
  required final AgentStatusEntry? status,
  required final bool hasTerminalTabs,
  required final bool isActive,
  required final String? activeTabId,
  required final bool showProject,
  required final bool expanded,
  required final bool isPinnedCopy,
  required final VoidCallback onTap,
  required final VoidCallback onOpenFolder,
  required final ValueChanged<ExternalEditorKind> onOpenExternally,
  required final ExternalEditorSpec? externalEditor,
  required final List<ExternalEditorSpec> installedExternalEditors,
  required final VoidCallback onCopyPath,
  required final VoidCallback onOpenInBrowser,
  required final VoidCallback onOpenProjectSettings,
  required final VoidCallback onSleep,
  required final VoidCallback onArchive,
  required final VoidCallback onRestore,
  required final VoidCallback onToggleExpanded,
  required final String fileManagerLabel,
  required final VoidCallback onRename,
  required final VoidCallback onSetPinned,
  final VoidCallback? onPinWorkspaceTree,
  final VoidCallback? onUnpinWorkspaceTree,
  required final VoidCallback onManageTags,
  required final VoidCallback onSetParent,
  required final _TerminalTabCallback onSelectTerminal,
  required final _TerminalTabCallback onCloseTerminal,

  /// A host-backed transfer callback; null means unsupported, not "copy".
  final Future<void> Function(WorkbenchTabDragData data, Workspace destination)?
  onTransferTerminalTab,
  final int visibleChildCount = 0,
  final bool childrenCollapsed = false,
  final VoidCallback? onToggleChildren,
  final VoidCallback? onSetSection,
  final VoidCallback? onClearSection,
  final VoidCallback? onClearParent,
  final VoidCallback? onDelete,
}) extends StatefulWidget {
  @override
  State<_WorkspaceRow> createState() => _WorkspaceRowState();
}

class _WorkspaceRowState extends State<_WorkspaceRow> {
  /// Fixed leading slot so the status dot (8) and agent glyphs (~12–13) do not
  /// shift the workspace name when the indicator swaps.
  static const double _statusSlotSize = 14;

  bool _hovered = false;

  String _buildBranchLabel() {
    final branch = widget.workspace.branch;
    if (branch != null && branch.isNotEmpty) {
      return branch;
    }
    if (widget.project.isFolder) {
      return 'Local Folder';
    }
    return 'Git Repository';
  }

  List<String> _tagLabels() {
    final source = widget.workspace.tagNames.isNotEmpty
        ? widget.workspace.tagNames
        : widget.workspace.tagIds;
    return source
        .map((tag) => tag.trim())
        .where((tag) => tag.isNotEmpty)
        .toList(growable: false);
  }

  String? _remoteHostId() {
    final hostId = widget.workspace.hostId.trim();
    if (hostId.isEmpty || hostId == 'local') {
      return null;
    }
    return hostId;
  }

  @override
  Widget build(BuildContext context) {
    return DragTarget<WorkbenchTabDragData>(
      onWillAcceptWithDetails: (details) =>
          widget.onTransferTerminalTab != null &&
          details.data.canTransferTo(
            targetWorkspaceId: widget.workspace.id,
            targetHostId: widget.workspace.hostId,
            targetArchived: widget.workspace.isArchived,
          ),
      onAcceptWithDetails: (details) {
        final transfer = widget.onTransferTerminalTab;
        if (transfer == null) return;
        unawaited(
          transfer(details.data, widget.workspace).catchError((Object error) {
            AleraToast.publish(message: 'Could not move Terminal tab: $error');
          }),
        );
      },
      builder: (context, candidates, rejected) =>
          _buildWorkspaceRow(context, dropTarget: candidates.isNotEmpty),
    );
  }

  Widget _buildWorkspaceRow(BuildContext context, {required bool dropTarget}) {
    final theme = Theme.of(context);
    final isActive = widget.isActive;
    final branchLabel = _buildBranchLabel();
    final tags = _tagLabels();
    final hostId = _remoteHostId();
    final hasAgents = widget.agentRuns.isNotEmpty;
    final showProject = widget.showProject;

    return MouseRegion(
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        onSecondaryTapDown: (details) =>
            _showContextMenu(context, details.globalPosition),
        child: Padding(
          padding: const EdgeInsets.symmetric(vertical: AleraTokens.space2),
          child: AnimatedContainer(
            duration: AleraTokens.durationMid,
            decoration: BoxDecoration(
              color: isActive || dropTarget
                  ? AleraTokens.surfaceElevated
                  : (_hovered ? AleraTokens.surface : Colors.transparent),
              border: isActive || dropTarget
                  ? Border.all(
                      color: AleraTokens.accent,
                      width: AleraTokens.strokeThin,
                    )
                  : null,
              borderRadius: BorderRadius.circular(AleraTokens.radiusLg),
            ),
            child: InkWell(
              key: ValueKey<String>(
                'workspace-row:${widget.isPinnedCopy ? 'pinned' : 'regular'}:${widget.workspace.id}',
              ),
              onTap: widget.onTap,
              mouseCursor: SystemMouseCursors.click,
              borderRadius: .circular(AleraTokens.radiusLg),
              child: Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: AleraTokens.space12,
                  vertical: AleraTokens.space6,
                ),
                child: Column(
                  crossAxisAlignment: .stretch,
                  mainAxisSize: .min,
                  children: <Widget>[
                    Row(
                      crossAxisAlignment: .center,
                      children: <Widget>[
                        SizedBox.square(
                          dimension: _statusSlotSize,
                          child: Center(
                            // One widget type in this slot regardless of state:
                            // swapping types here destroyed the element and
                            // restarted the spinner whenever an agent started
                            // or finished.
                            child: AgentRunStateIndicator(
                              key: const ValueKey<String>(
                                'workspace-status-glyph',
                              ),
                              status: widget.status,
                              size: _statusSlotSize - 1,
                              idleDotActive: isActive || widget.hasTerminalTabs,
                            ),
                          ),
                        ),
                        const SizedBox(width: AleraTokens.space8),
                        Expanded(
                          child: Align(
                            alignment: Alignment.centerLeft,
                            child: Row(
                              mainAxisSize: .min,
                              children: <Widget>[
                                Flexible(
                                  child:
                                      TerminalPathDraggable<
                                        TerminalPathDragData
                                      >(
                                        data: SidebarWorktreeDragData(
                                          paths: <String>[
                                            widget.workspace.path,
                                          ],
                                          place: (
                                            projectId: widget.project.id,
                                            workspaceId: widget.workspace.id,
                                            tabId: null,
                                          ),
                                        ),
                                        feedback: SidebarDragLabel(
                                          label: widget.workspace.name,
                                        ),
                                        child: AleraSearchHighlightedText(
                                          text: widget.workspace.name,
                                          query: widget.searchQuery,
                                          maxLines: 1,
                                          overflow: .ellipsis,
                                          style: theme.textTheme.bodyMedium
                                              ?.copyWith(
                                                color:
                                                    widget.workspace.isArchived
                                                    ? AleraTokens
                                                          .foregroundMuted
                                                    : AleraTokens.foreground,
                                                fontWeight: .w600,
                                              ),
                                        ),
                                      ),
                                ),
                                if (showProject) ...<Widget>[
                                  const SizedBox(width: AleraTokens.space6),
                                  Tooltip(
                                    message: widget.project.name,
                                    child: const Icon(
                                      AleraIcons.folderSpecial,
                                      size: 12,
                                      color: AleraTokens.foregroundMuted,
                                      key: Key('workspace-tray-project'),
                                    ),
                                  ),
                                ],
                                if (WorkspaceRoleBadge.hasRole(
                                  widget.workspace,
                                )) ...<Widget>[
                                  const SizedBox(width: AleraTokens.space6),
                                  const Tooltip(
                                    message: 'Default workspace',
                                    child: Icon(
                                      AleraIcons.workspaceMain,
                                      size: 12,
                                      color: AleraTokens.foregroundMuted,
                                      key: Key('workspace-tray-home'),
                                    ),
                                  ),
                                ],
                                if (widget.workspace.isPinned) ...<Widget>[
                                  const SizedBox(width: AleraTokens.space6),
                                  const Tooltip(
                                    message: 'Pinned workspace',
                                    child: Icon(
                                      AleraIcons.pin,
                                      size: 12,
                                      color: AleraTokens.foregroundMuted,
                                      key: Key('workspace-tray-pinned'),
                                    ),
                                  ),
                                ],
                                const SizedBox(width: AleraTokens.space6),
                                Tooltip(
                                  message: branchLabel,
                                  child: const Icon(
                                    AleraIcons.gitBranch,
                                    size: 12,
                                    color: AleraTokens.foregroundMuted,
                                    key: Key('workspace-tray-branch'),
                                  ),
                                ),
                                Consumer(
                                  builder: (context, ref, child) {
                                    final summary = ref.watch(
                                      workspacePullRequestSummaryProvider(
                                        widget.workspace.id,
                                      ),
                                    );
                                    if (summary == null) {
                                      return const SizedBox.shrink();
                                    }
                                    return Row(
                                      mainAxisSize: .min,
                                      children: <Widget>[
                                        const SizedBox(
                                          width: AleraTokens.space6,
                                        ),
                                        WorkspacePullRequestStatusIndicator(
                                          key: const Key(
                                            'workspace-tray-pull-request',
                                          ),
                                          summary: summary,
                                        ),
                                      ],
                                    );
                                  },
                                ),
                                if (tags.isNotEmpty) ...<Widget>[
                                  const SizedBox(width: AleraTokens.space6),
                                  Tooltip(
                                    message: tags.join(', '),
                                    child: Row(
                                      mainAxisSize: .min,
                                      children: <Widget>[
                                        const Icon(
                                          AleraIcons.tag,
                                          size: 12,
                                          color: AleraTokens.foregroundMuted,
                                          key: Key('workspace-tray-tags'),
                                        ),
                                        const SizedBox(
                                          width: AleraTokens.space2,
                                        ),
                                        Text(
                                          '${tags.length}',
                                          style: theme.textTheme.labelSmall
                                              ?.copyWith(
                                                color:
                                                    AleraTokens.foregroundMuted,
                                                fontWeight: .w600,
                                              ),
                                        ),
                                      ],
                                    ),
                                  ),
                                ],
                                if (hostId != null) ...<Widget>[
                                  const SizedBox(width: AleraTokens.space6),
                                  Tooltip(
                                    message: 'Host: $hostId',
                                    child: const Icon(
                                      AleraIcons.host,
                                      size: 12,
                                      color: AleraTokens.foregroundMuted,
                                      key: Key('workspace-tray-host'),
                                    ),
                                  ),
                                ],
                              ],
                            ),
                          ),
                        ),
                        _WorkspaceOperationLabel(
                          workspaceId: widget.workspace.id,
                        ),
                        if (widget.visibleChildCount > 0 &&
                            widget.onToggleChildren != null) ...<Widget>[
                          const SizedBox(width: AleraTokens.space8),
                          _WorkspaceChildrenToggle(
                            key: const Key('workspace-tray-children'),
                            visibleChildCount: widget.visibleChildCount,
                            childrenCollapsed: widget.childrenCollapsed,
                            onToggle: widget.onToggleChildren!,
                          ),
                        ],
                      ],
                    ),
                    if (hasAgents)
                      Padding(
                        padding: const EdgeInsets.only(
                          left: AleraTokens.space20,
                        ),
                        child: _WorkspaceAgentSection(
                          workspace: widget.workspace,
                          projectId: widget.project.id,
                          runs: widget.agentRuns,
                          groups: widget.agentRunGroups,
                          workspaceIsActive: widget.isActive,
                          activeTabId: widget.activeTabId,
                          expanded: widget.expanded,
                          onToggle: widget.onToggleExpanded,
                          onSelectTerminal: widget.onSelectTerminal,
                          onCloseTerminal: widget.onCloseTerminal,
                        ),
                      ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// The running removal or sleep of this workspace, or why the last one failed.
class const _WorkspaceOperationLabel({required final String workspaceId})
    extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final progress = ref.watch(
      workspaceOperationProgressControllerProvider.select(
        (running) => running[workspaceId],
      ),
    );
    if (progress == null) return const SizedBox.shrink();
    final removing = progress.operation == WorkspaceOperation.remove;
    final failure = progress.failure;
    final place = progress.place;
    final step = progress.step.label;
    final label = failure != null
        ? context.tr(removing ? 'Removal Failed' : 'Sleep Failed')
        : <String>[
            context.tr(removing ? 'Removing' : 'Sleeping'),
            if (place != null) ' ${place.$1}/${place.$2}',
            if (step != null) ' · ${context.tr(step)}',
          ].join();
    return Padding(
      padding: const EdgeInsets.only(left: AleraTokens.space8),
      child: Tooltip(
        message: failure == null ? label : '$label\n$failure',
        child: Row(
          key: const Key('workspace-operation-progress'),
          mainAxisSize: .min,
          children: <Widget>[
            if (failure == null)
              const SizedBox.square(
                dimension: 12,
                child: CircularProgressIndicator(
                  strokeWidth: AleraTokens.strokeThin,
                ),
              )
            else
              const Icon(
                AleraIcons.warning,
                size: 12,
                color: AleraTokens.error,
              ),
            const SizedBox(width: AleraTokens.space4),
            Text(
              label,
              style: Theme.of(context).textTheme.labelSmall?.copyWith(
                color: failure == null
                    ? AleraTokens.foregroundMuted
                    : AleraTokens.error,
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// Count and chevron that show or hide a workspace's nested children.
class const _WorkspaceChildrenToggle({
  super.key,
  required final int visibleChildCount,
  required final bool childrenCollapsed,
  required final VoidCallback onToggle,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return _TrayIconItem(
      tooltip: childrenCollapsed
          ? 'Show Child Workspaces'
          : 'Hide Child Workspaces',
      onTap: onToggle,
      child: Row(
        mainAxisSize: .min,
        children: <Widget>[
          const Icon(
            AleraIcons.workspaceChildren,
            size: 12,
            color: AleraTokens.foregroundMuted,
          ),
          const SizedBox(width: AleraTokens.space2),
          Text(
            '$visibleChildCount',
            style: Theme.of(context).textTheme.labelSmall?.copyWith(
              color: AleraTokens.foregroundMuted,
              fontWeight: .w600,
            ),
          ),
          const SizedBox(width: AleraTokens.space2),
          Icon(
            childrenCollapsed
                ? AleraIcons.chevronRight
                : AleraIcons.chevronDown,
            size: 12,
            color: AleraTokens.foregroundMuted,
          ),
        ],
      ),
    );
  }
}

class const _TrayIconItem({
  super.key,
  required final String tooltip,
  required final Widget child,
  final VoidCallback? onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final content = Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: AleraTokens.space4,
        vertical: AleraTokens.space2,
      ),
      child: child,
    );
    return Tooltip(
      message: tooltip,
      child: onTap == null
          ? content
          : InkWell(
              onTap: onTap,
              mouseCursor: SystemMouseCursors.click,
              borderRadius: .circular(AleraTokens.radiusSm),
              child: content,
            ),
    );
  }
}
