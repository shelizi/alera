part of 'project_workbench_sidebar.dart';

class const _AgentRunRow({
  super.key,
  required final WorkspaceTabRecord tab,

  /// Where it is, for the group chat.
  required final ManagementRoomPlace place,
  required final AgentStatusEntry? status,
  required final AgentType agentType,
  required final WorkspaceAgentGroupKind? displayKind,
  required final bool isActive,
  required final VoidCallback onTap,
  required final VoidCallback onClose,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<_AgentRunRow> createState() => _AgentRunRowState();
}

class _AgentRunRowState extends ConsumerState<_AgentRunRow> {
  bool _hovered = false;
  bool _expanded = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final isActive = widget.isActive;
    final actionsVisible = _hovered || isActive;
    ref.watch(agentTitleAvailableProvider);
    ref.watch(automaticTabTitleAvailableProvider);
    final showTabTitle = ref.watch(
      settingsControllerProvider.select(
        (settings) => settings.agents.showTabTitlesInSidebar,
      ),
    );
    final showTaskSummaries = ref.watch(
      settingsControllerProvider.select(
        (settings) => settings.agents.showTaskSummariesInSidebar,
      ),
    );
    final (:description, :tooltip, :progress) = _agentRunText(
      context,
      tab: widget.tab,
      status: widget.status,
      agentType: widget.agentType,
      displayKind: widget.displayKind,
      showTaskSummaries: showTaskSummaries,
      showTabTitle: showTabTitle,
    );
    return MouseRegion(
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        onSecondaryTapDown: (details) => unawaited(
          _openAgentRunContextMenu(
            context,
            ref,
            tab: widget.tab,
            globalPosition: details.globalPosition,
          ),
        ),
        child: AnimatedContainer(
          width: .infinity,
          duration: AleraTokens.durationFast,
          decoration: BoxDecoration(
            color: isActive
                ? AleraTokens.accentSubtle
                : (_hovered ? AleraTokens.surface : Colors.transparent),
            borderRadius: BorderRadius.circular(AleraTokens.radiusSm),
          ),
          child: InkWell(
            onTap: widget.onTap,
            mouseCursor: SystemMouseCursors.click,
            borderRadius: .circular(AleraTokens.radiusSm),
            child: Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: AleraTokens.space6,
                vertical: AleraTokens.space4,
              ),
              child: Row(
                crossAxisAlignment: .center,
                children: <Widget>[
                  Tooltip(
                    message: tooltip,
                    constraints: const BoxConstraints(maxWidth: 480),
                    child: switch (widget.displayKind) {
                      final kind? => WorkspaceAgentGroupGlyph(
                        kind: kind,
                        size: 12,
                      ),
                      null => const SizedBox.square(
                        dimension: 12,
                        child: Center(child: AleraStatusDot(active: false)),
                      ),
                    },
                  ),
                  const SizedBox(width: AleraTokens.space6),
                  Tooltip(
                    message: tooltip,
                    constraints: const BoxConstraints(maxWidth: 480),
                    child: AgentIdentityIcon(
                      agentType: widget.agentType,
                      size: 13,
                      color: isActive
                          ? AleraTokens.foreground
                          : AleraTokens.foregroundMuted,
                    ),
                  ),
                  const SizedBox(width: AleraTokens.space6),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      mainAxisSize: MainAxisSize.min,
                      children: <Widget>[
                        Tooltip(
                          message: tooltip,
                          constraints: const BoxConstraints(maxWidth: 480),
                          child: TerminalPathDraggable<SidebarPlaceDragData>(
                            data: SidebarPlaceDragData(place: widget.place),
                            feedback: SidebarDragLabel(
                              label: description.split('\n').first,
                            ),
                            child: Text(
                              description,
                              maxLines: showTaskSummaries
                                  ? (_expanded ? null : 4)
                                  : 1,
                              overflow: showTaskSummaries && _expanded
                                  ? null
                                  : TextOverflow.ellipsis,
                              style: theme.textTheme.labelSmall?.copyWith(
                                color: isActive
                                    ? AleraTokens.foreground
                                    : AleraTokens.foregroundMuted,
                                fontWeight: showTaskSummaries || isActive
                                    ? FontWeight.w600
                                    : FontWeight.w500,
                              ),
                            ),
                          ),
                        ),
                        if (showTaskSummaries &&
                            progress.isNotEmpty) ...<Widget>[
                          const SizedBox(height: 3),
                          Tooltip(
                            message: tooltip,
                            constraints: const BoxConstraints(maxWidth: 480),
                            child: Text(
                              '最新回報：$progress',
                              maxLines: _expanded ? null : 2,
                              overflow: _expanded
                                  ? null
                                  : TextOverflow.ellipsis,
                              style: theme.textTheme.labelSmall?.copyWith(
                                color: AleraTokens.foregroundMuted,
                              ),
                            ),
                          ),
                        ],
                        if (showTaskSummaries &&
                            (description.length > 75 || progress.length > 55))
                          InkWell(
                            onTap: () => setState(() => _expanded = !_expanded),
                            child: Padding(
                              padding: const EdgeInsets.only(top: 3),
                              child: Text(
                                _expanded ? '收合' : '展開全文',
                                style: theme.textTheme.labelSmall?.copyWith(
                                  color: AleraTokens.accent,
                                ),
                              ),
                            ),
                          ),
                      ],
                    ),
                  ),
                  IgnorePointer(
                    ignoring: !actionsVisible,
                    child: AnimatedOpacity(
                      opacity: actionsVisible ? 1 : 0,
                      duration: AleraTokens.durationFast,
                      child: Padding(
                        padding: const EdgeInsets.only(
                          left: AleraTokens.space4,
                        ),
                        child: AleraIconButton(
                          tooltip: 'Close Terminal',
                          onPressed: widget.onClose,
                          icon: AleraIcons.close,
                          iconSize: 12,
                          minSize: 20,
                          borderRadius: AleraTokens.radiusSm,
                        ),
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

typedef _AgentRunText = ({String description, String tooltip, String progress});

/// The detailed row and the icon strip describe a run with the same text.
_AgentRunText _agentRunText(
  BuildContext context, {
  required WorkspaceTabRecord tab,
  required AgentStatusEntry? status,
  required AgentType agentType,
  required WorkspaceAgentGroupKind? displayKind,
  required bool showTaskSummaries,
  required bool showTabTitle,
}) {
  if (status == null || displayKind == null) {
    return _quietAgentRunText(tab, agentType, showTabTitle: showTabTitle);
  }
  final groupLabel = context.tr(workspaceAgentGroupLabel(displayKind));
  final presentation = agentSessionPresentation(
    showTaskSummaries: showTaskSummaries,
    tab: tab,
    status: status,
    showTabTitle: showTabTitle,
  );
  final description =
      presentation?.taskTitle ??
      _agentRunDescription(
        status,
        displayKind: displayKind,
        groupLabel: groupLabel,
      );
  return (
    description: description,
    tooltip: presentation == null
        ? description
        : agentSessionTooltip(
            presentation,
            (label) => context.tr(label),
            stateLabel: groupLabel,
          ),
    progress: presentation?.progress ?? '',
  );
}

/// Without a status only the Agent and its tab are known, so nothing here may
/// read as a state.
_AgentRunText _quietAgentRunText(
  WorkspaceTabRecord tab,
  AgentType agentType, {
  required bool showTabTitle,
}) {
  final name = agentDisplayName(agentType);
  final title = tab.title.trim();
  final hasOwnTitle = title.isNotEmpty && title != name;
  return (
    description: hasOwnTitle && (showTabTitle || tab.hasManualTitle)
        ? title
        : name,
    tooltip: hasOwnTitle ? '$name\n\n$title' : name,
    progress: '',
  );
}

/// [onClose] adds a close action for surfaces without their own close button.
Future<void> _openAgentRunContextMenu(
  BuildContext context,
  WidgetRef ref, {
  required WorkspaceTabRecord tab,
  required Offset globalPosition,
  VoidCallback? onClose,
}) async {
  final titlesAvailable = ref.read(agentTitleAvailableProvider).value == true;
  final namedByUser =
      isTabNamedByUser(tab) &&
      ref.read(automaticTabTitleAvailableProvider).value == true;
  if (!titlesAvailable && !namedByUser && onClose == null) {
    return;
  }
  final overlay =
      Navigator.of(context).overlay!.context.findRenderObject()! as RenderBox;
  final selected = await showMenu<String>(
    context: context,
    position: RelativeRect.fromRect(
      Rect.fromPoints(globalPosition, globalPosition),
      Offset.zero & overlay.size,
    ),
    items: <PopupMenuEntry<String>>[
      if (titlesAvailable)
        AleraDropdownEntry<String>(
          value: 'generateTitle',
          label: agentTitleActionLabel(tab.payload),
          enabled: !isAgentTitleGenerating(tab.payload),
          leading: const Icon(AleraIcons.ai, size: 16),
        ),
      if (namedByUser)
        const AleraDropdownEntry<String>(
          value: 'useAutomaticTitle',
          label: 'Use Automatic Title',
          leading: Icon(AleraIcons.refresh, size: 16),
        ),
      if (onClose != null)
        const AleraDropdownEntry<String>(
          value: 'close',
          label: 'Close Terminal',
          leading: Icon(AleraIcons.close, size: 16),
        ),
    ],
  );
  if (!context.mounted) {
    return;
  }
  if (selected == 'close') {
    onClose?.call();
    return;
  }
  if (selected == 'useAutomaticTitle') {
    try {
      await ref.read(agentTitleServiceProvider).useAutomaticTitle(tab);
    } on Object catch (error) {
      AleraToast.publish(
        message: 'Could not change title: $error',
        tone: .error,
      );
    }
    return;
  }
  if (selected != 'generateTitle') {
    return;
  }
  try {
    await ref.read(agentTitleServiceProvider).generate(tab);
  } on Object catch (error) {
    AleraToast.publish(
      message: 'Could not generate title: $error',
      tone: .error,
    );
  }
}

String _agentRunDescription(
  AgentStatusEntry status, {
  required WorkspaceAgentGroupKind displayKind,
  String? groupLabel,
}) {
  // The concise, pre-Agent-Context row is the default presentation.
  if (displayKind == WorkspaceAgentGroupKind.working) {
    final toolName = status.toolName?.trim() ?? '';
    final toolInput = status.toolInput?.trim() ?? '';
    if (toolName.isNotEmpty && toolInput.isNotEmpty) {
      return '$toolName: $toolInput';
    }
    if (toolName.isNotEmpty) {
      return toolName;
    }
  }
  final assistantMessage = status.lastAssistantMessage?.trim() ?? '';
  if (assistantMessage.isNotEmpty) {
    return assistantMessage;
  }
  return '${agentDisplayName(status.agentType)} · ${groupLabel ?? workspaceAgentGroupLabel(displayKind)}';
}
