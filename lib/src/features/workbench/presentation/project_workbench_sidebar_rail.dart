part of 'project_workbench_sidebar.dart';

/// Pages and tools of the whole app, at the far left. It stays when the
/// Projects list is collapsed, so nothing in it moves.
class const _SidebarRail({
  required final bool collapsed,
  required final VoidCallback onToggleCollapsed,
  required final VoidCallback? onOpenGroupChat,
  required final VoidCallback onOpenAutomations,
  required final VoidCallback onOpenCommandPalette,
  required final VoidCallback onOpenSettings,

  /// Shown in the middle while the list is collapsed.
  final Widget? projects,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final agents = ref.watch(globalAgentDashboardNavigationProvider);
    final chat = ref.watch(
      managementBotTabsProvider.select(
        (state) => state.visible ? state.activeId : null,
      ),
    );
    final dashboard = ref.read(globalAgentDashboardNavigationProvider.notifier);
    final attention = ref.watch(agentFeedAttentionCountProvider);
    return Container(
      width: AleraTokens.sidebarCollapsedWidth,
      decoration: const BoxDecoration(
        color: AleraTokens.surface,
        border: Border(right: BorderSide(color: AleraTokens.borderSubtle)),
      ),
      child: Column(
        children: <Widget>[
          SizedBox(
            height: AleraTokens.sidebarHeaderHeight,
            child: Center(
              child: AleraIconButton(
                tooltip: collapsed ? 'Expand Sidebar' : 'Collapse Sidebar',
                icon: AleraIcons.sidebarToggle,
                onPressed: onToggleCollapsed,
              ),
            ),
          ),
          const Divider(height: 1, color: AleraTokens.borderSubtle),
          const SizedBox(height: AleraTokens.space4),
          _RailButton(
            key: const Key('sidebar-rail-workspace'),
            tooltip: 'Workspace',
            icon: AleraIcons.workspacePage,
            selected: !agents && chat == null,
            onPressed: () {
              dashboard.close();
              ref.read(managementBotTabsProvider.notifier).showWorkspace();
            },
          ),
          if (onOpenGroupChat != null)
            _RailButton(
              key: const Key('sidebar-rail-group-chat'),
              tooltip: 'Group Chat',
              icon: AleraIcons.groupChat,
              selected: !agents && chat == ManagementBotTab.roomId,
              onPressed: onOpenGroupChat!,
            ),
          // Counts the Agents that wait for the user or have an unseen result.
          Badge.count(
            key: const Key('global-agents-badge'),
            count: attention,
            isLabelVisible: attention > 0,
            backgroundColor: AleraTokens.warning,
            textColor: AleraTokens.bg,
            child: _RailButton(
              tooltip: 'Global Agents',
              icon: AleraIcons.agentFeed,
              selected: agents,
              onPressed: dashboard.open,
            ),
          ),
          _RailButton(
            tooltip: 'Automations',
            icon: AleraIcons.automations,
            onPressed: onOpenAutomations,
          ),
          if (projects case final projects?) ...[
            const SizedBox(height: AleraTokens.space4),
            const Divider(height: 1, color: AleraTokens.borderSubtle),
            Expanded(child: projects),
            const Divider(height: 1, color: AleraTokens.borderSubtle),
            const SizedBox(height: AleraTokens.space4),
          ] else
            const Spacer(),
          _RailButton(
            tooltip: 'Command Palette',
            icon: AleraIcons.keyboard,
            onPressed: onOpenCommandPalette,
          ),
          _RailButton(
            tooltip: 'Settings',
            icon: AleraIcons.settings,
            onPressed: onOpenSettings,
          ),
          const SizedBox(height: AleraTokens.space4),
        ],
      ),
    );
  }
}

class const _RailButton({
  super.key,
  required final String tooltip,
  required final IconData icon,
  required final VoidCallback onPressed,
  final bool selected = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Semantics(
    selected: selected,
    child: Padding(
      padding: const EdgeInsets.symmetric(vertical: AleraTokens.space6),
      child: AleraIconButton(
        tooltip: tooltip,
        icon: icon,
        iconColor: selected
            ? AleraTokens.foreground
            : AleraTokens.foregroundMuted,
        backgroundColor: selected ? AleraTokens.surfaceElevated : null,
        onPressed: onPressed,
      ),
    ),
  );
}
