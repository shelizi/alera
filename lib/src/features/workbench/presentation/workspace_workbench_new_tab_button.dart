part of 'workspace_workbench_view.dart';

sealed class _NewTabMenuAction {
  const _NewTabMenuAction();
}

final class _NewTerminalMenuAction extends _NewTabMenuAction {
  const _NewTerminalMenuAction();
}

final class _NewUntitledFileMenuAction extends _NewTabMenuAction {
  const _NewUntitledFileMenuAction();
}

final class _NewWebPreviewMenuAction extends _NewTabMenuAction {
  const _NewWebPreviewMenuAction();
}

final class _NewAgentMenuAction extends _NewTabMenuAction {
  const _NewAgentMenuAction(this.agentType);

  final AgentType agentType;
}

class const _NewTabButton({
  required final String groupId,
  required final VoidCallback onCreateTab,
  final VoidCallback? onCreateUntitledTab,
  required final VoidCallback onCreateWebPreview,
  required final ValueChanged<AgentType> onCreateAgentTab,
}) extends ConsumerWidget {
  Future<void> _openMenu(
    BuildContext context,
    List<AgentType> detectedAgents,
  ) async {
    final button = context.findRenderObject()! as RenderBox;
    final overlay =
        Navigator.of(context).overlay!.context.findRenderObject()! as RenderBox;
    final topLeft = button.localToGlobal(
      button.size.bottomLeft(.zero),
      ancestor: overlay,
    );
    final bottomRight = button.localToGlobal(
      button.size.bottomRight(.zero),
      ancestor: overlay,
    );
    final selected = await showMenu<_NewTabMenuAction>(
      context: context,
      position: .fromRect(
        .fromPoints(topLeft, bottomRight),
        Offset.zero & overlay.size,
      ),
      items: <PopupMenuEntry<_NewTabMenuAction>>[
        if (onCreateUntitledTab != null)
          const AleraDropdownEntry<_NewTabMenuAction>(
            value: _NewUntitledFileMenuAction(),
            label: 'New File',
            leading: Icon(
              AleraIcons.file,
              size: 16,
              color: AleraTokens.foregroundMuted,
            ),
          ),
        const AleraDropdownEntry<_NewTabMenuAction>(
          key: ValueKey<String>('workbench-new-terminal-menu-item'),
          value: _NewTerminalMenuAction(),
          label: 'New Terminal',
          leading: Icon(
            AleraIcons.terminal,
            size: 16,
            color: AleraTokens.foregroundMuted,
          ),
        ),
        const AleraDropdownEntry<_NewTabMenuAction>(
          key: ValueKey<String>('workbench-new-web-preview-menu-item'),
          value: _NewWebPreviewMenuAction(),
          label: 'New Web Preview',
          leading: Icon(
            AleraIcons.public,
            size: 16,
            color: AleraTokens.foregroundMuted,
          ),
        ),
        if (detectedAgents.isNotEmpty)
          const PopupMenuDivider(height: AleraTokens.space8),
        for (final agentType in detectedAgents)
          AleraDropdownEntry<_NewTabMenuAction>(
            value: _NewAgentMenuAction(agentType),
            label: agentDisplayName(agentType),
            localizeLabel: false,
            leading: AgentIdentityIcon(
              agentType: agentType,
              size: 16,
              showTooltip: false,
            ),
          ),
      ],
    );

    if (selected == null) {
      return;
    }

    switch (selected) {
      case _NewUntitledFileMenuAction():
        onCreateUntitledTab?.call();
      case _NewTerminalMenuAction():
        onCreateTab();
      case _NewWebPreviewMenuAction():
        onCreateWebPreview();
      case _NewAgentMenuAction(:final agentType):
        onCreateAgentTab(agentType);
    }
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final detectedAgents =
        ref.watch(installedAgentClisProvider).asData?.value ??
        const <AgentType>[];
    return AleraIconButton(
      key: const ValueKey<String>('workbench-new-tab-button'),
      tooltip: 'New Tab',
      icon: AleraIcons.add,
      iconSize: 16,
      minSize: 28,
      hoverColor: AleraTokens.surfaceElevated,
      borderRadius: AleraTokens.radiusSm,
      onPressed: () async {
        // An Agent may have been installed since; a slow look keeps the old
        // list and is there at the next opening.
        final agents = await ref
            .refresh(installedAgentClisProvider.future)
            .timeout(
              const Duration(milliseconds: 500),
              onTimeout: () => detectedAgents,
            )
            .catchError((Object _) => detectedAgents);
        if (context.mounted) await _openMenu(context, agents);
      },
    );
  }
}
