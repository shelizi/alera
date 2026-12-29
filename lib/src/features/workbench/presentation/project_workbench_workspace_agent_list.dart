part of 'project_workbench_sidebar.dart';

/// A workspace's agents: the icon strip, with the detailed rows below it when
/// expanded, or only the rows when the user prefers the list layout.
class const _WorkspaceAgentSection({
  required final Workspace workspace,
  required final String projectId,
  required final List<WorkspaceAgentRun> runs,
  required final List<WorkspaceAgentRunGroup> groups,
  required final bool workspaceIsActive,
  required final String? activeTabId,
  required final bool expanded,
  required final VoidCallback onToggle,
  required final _TerminalTabCallback onSelectTerminal,
  required final _TerminalTabCallback onCloseTerminal,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final asList = ref.watch(
      workbenchControllerProvider.select(
        (state) => state.viewPrefs.showAgentsAsList,
      ),
    );
    return Column(
      crossAxisAlignment: .stretch,
      mainAxisSize: .min,
      children: <Widget>[
        if (!asList) ...<Widget>[
          const SizedBox(height: AleraTokens.space2),
          _WorkspaceAgentIcons(
            workspace: workspace,
            runs: runs,
            groups: groups,
            workspaceIsActive: workspaceIsActive,
            activeTabId: activeTabId,
            expanded: expanded,
            onToggle: onToggle,
            onSelectTerminal: onSelectTerminal,
            onCloseTerminal: onCloseTerminal,
          ),
        ],
        if (asList || expanded) ...<Widget>[
          const SizedBox(height: AleraTokens.space4),
          _WorkspaceAgentRunList(
            workspace: workspace,
            projectId: projectId,
            runs: runs,
            groups: groups,
            workspaceIsActive: workspaceIsActive,
            activeTabId: activeTabId,
            onSelectTerminal: onSelectTerminal,
            onCloseTerminal: onCloseTerminal,
          ),
        ],
      ],
    );
  }
}

class const _WorkspaceAgentRunList({
  required final Workspace workspace,
  required final String projectId,
  required final List<WorkspaceAgentRun> runs,
  required final List<WorkspaceAgentRunGroup> groups,
  required final bool workspaceIsActive,
  required final String? activeTabId,
  required final _TerminalTabCallback onSelectTerminal,
  required final _TerminalTabCallback onCloseTerminal,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final kindByTabId = _agentKindByTabId(groups);
    return Column(
      crossAxisAlignment: .stretch,
      mainAxisSize: .min,
      children: <Widget>[
        // Keyed by tab so each row keeps its identity and state across the
        // status updates that refresh this list.
        for (final run in runs)
          _AgentRunRow(
            key: ValueKey<String>(run.tab.id),
            tab: run.tab,
            place: (
              projectId: projectId,
              workspaceId: workspace.id,
              tabId: run.tab.id,
            ),
            status: run.status,
            agentType: run.agentType,
            displayKind: kindByTabId[run.tab.id],
            isActive: workspaceIsActive && activeTabId == run.tab.id,
            onTap: () => onSelectTerminal(workspace, run.tab.id),
            onClose: () => onCloseTerminal(workspace, run.tab.id),
          ),
      ],
    );
  }
}

/// Wires a workspace's agent runs into the presentational icon strip.
class const _WorkspaceAgentIcons({
  required final Workspace workspace,
  required final List<WorkspaceAgentRun> runs,
  required final List<WorkspaceAgentRunGroup> groups,
  required final bool workspaceIsActive,
  required final String? activeTabId,
  required final bool expanded,
  required final VoidCallback onToggle,
  required final _TerminalTabCallback onSelectTerminal,
  required final _TerminalTabCallback onCloseTerminal,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    ref.watch(agentTitleAvailableProvider);
    ref.watch(automaticTabTitleAvailableProvider);
    final (showTaskSummaries, showTabTitle) = ref.watch(
      settingsControllerProvider.select(
        (settings) => (
          settings.agents.showTaskSummariesInSidebar,
          settings.agents.showTabTitlesInSidebar,
        ),
      ),
    );
    final kindByTabId = _agentKindByTabId(groups);
    return WorkspaceAgentIconStrip(
      key: const Key('workspace-agent-icons'),
      expanded: expanded,
      onToggle: onToggle,
      items: <WorkspaceAgentIconStripItem>[
        for (final run in runs)
          () {
            final kind = kindByTabId[run.tab.id];
            return WorkspaceAgentIconStripItem(
              id: run.tab.id,
              agentType: run.agentType,
              kind: kind,
              active: workspaceIsActive && activeTabId == run.tab.id,
              tooltip: _agentRunText(
                context,
                tab: run.tab,
                status: run.status,
                agentType: run.agentType,
                displayKind: kind,
                showTaskSummaries: showTaskSummaries,
                showTabTitle: showTabTitle,
              ).tooltip,
              onTap: () => onSelectTerminal(workspace, run.tab.id),
              onSecondaryTap: (position) => unawaited(
                _openAgentRunContextMenu(
                  context,
                  ref,
                  tab: run.tab,
                  globalPosition: position,
                  onClose: () => onCloseTerminal(workspace, run.tab.id),
                ),
              ),
            );
          }(),
      ],
    );
  }
}

/// Tabs whose Agent reports no status are absent.
Map<String, WorkspaceAgentGroupKind> _agentKindByTabId(
  List<WorkspaceAgentRunGroup> groups,
) => <String, WorkspaceAgentGroupKind>{
  for (final group in groups)
    for (final run in group.runs) run.tab.id: group.kind,
};
