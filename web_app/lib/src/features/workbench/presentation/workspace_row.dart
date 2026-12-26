import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/hover_builder.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/presentation/sidebar_tiles.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// A workspace in the sidebar, with its Agents below it.
class const WorkspaceRow({
  super.key,
  required final WorkspaceTreeEntry entry,
  required final List<AgentPresenceSummary> agents,
  required final bool active,
  required final String? activeTabId,
  required final bool hasTerminals,

  /// Null when the group above already names the project.
  required final String? projectName,
  required final void Function({String? tabId}) onOpen,
  required final VoidCallback onToggleChildren,
  required final ValueChanged<Offset> onContextMenu,
}) extends StatelessWidget {
  static const _maxIndent = 4;

  @override
  Widget build(BuildContext context) {
    final workspace = entry.workspace;
    final depth = entry.depth > _maxIndent ? _maxIndent : entry.depth;
    return Padding(
      padding: EdgeInsets.fromLTRB(
        AleraTokens.space8 + AleraTokens.space12 * depth,
        AleraTokens.space2,
        AleraTokens.space8,
        AleraTokens.space2,
      ),
      child: HoverBuilder(
        builder: (context, hovered) => InkWell(
          onTap: onOpen,
          onSecondaryTapDown: (tap) => onContextMenu(tap.globalPosition),
          borderRadius: .circular(AleraTokens.radiusLg),
          child: AnimatedContainer(
            duration: AleraTokens.durationMid,
            padding: const EdgeInsets.symmetric(
              horizontal: AleraTokens.space12,
              vertical: AleraTokens.space6,
            ),
            decoration: BoxDecoration(
              color: active
                  ? AleraTokens.surfaceElevated
                  : hovered
                  ? AleraTokens.surface
                  : Colors.transparent,
              // Always there, so that selecting a row does not move its text.
              border: .all(
                color: active ? AleraTokens.accent : Colors.transparent,
                width: AleraWebTokens.strokeThin,
              ),
              borderRadius: .circular(AleraTokens.radiusLg),
            ),
            child: Column(
              crossAxisAlignment: .stretch,
              children: [
                _title(context, workspace),
                if (projectName case final name?)
                  Padding(
                    padding: const EdgeInsets.only(
                      left: AleraWebTokens.iconMd + AleraTokens.space8,
                    ),
                    child: Text(
                      name,
                      maxLines: 1,
                      overflow: .ellipsis,
                      style: Theme.of(context).textTheme.labelSmall,
                    ),
                  ),
                if (agents.isNotEmpty)
                  const SizedBox(height: AleraTokens.space4),
                for (final agent in agents)
                  SidebarAgentTile(
                    key: ValueKey(agent.terminalSessionId),
                    agent: agent,
                    active: active && agent.tabId == activeTabId,
                    onTap: () => onOpen(tabId: agent.tabId),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget _title(BuildContext context, WorkspaceSummary workspace) {
    final tags = workspace.tagNames;
    Widget icon(IconData icon, String tooltip) => Tooltip(
      message: tooltip,
      child: Icon(
        icon,
        size: AleraTokens.iconSm,
        color: AleraTokens.foregroundMuted,
      ),
    );
    return Row(
      spacing: AleraTokens.space6,
      children: [
        SizedBox.square(
          dimension: AleraWebTokens.iconMd,
          child: Center(
            child: switch (groupWorkspaceAgentRuns(agents)) {
              // The most urgent one comes first.
              [final first, ...] => AgentRunStateIndicator(
                status: first.runs.first,
              ),
              _ => AleraStatusDot(active: active || hasTerminals),
            },
          ),
        ),
        Expanded(
          child: Row(
            spacing: AleraTokens.space6,
            children: [
              Flexible(
                child: Text(
                  workspace.name,
                  maxLines: 1,
                  overflow: .ellipsis,
                  style: Theme.of(context).textTheme.bodyMedium
                      ?.copyWith(fontWeight: .w600),
                ),
              ),
              if (workspace.isMain) icon(LucideIcons.house, 'Main Workspace'),
              if (workspace.isPinned) icon(LucideIcons.pin, 'Pinned'),
              if (workspace.branch case final branch?)
                icon(LucideIcons.gitBranch, branch),
              if (tags.isNotEmpty) icon(LucideIcons.tag, tags.join(', ')),
            ],
          ),
        ),
        if (entry.hasVisibleChildren)
          InkWell(
            onTap: onToggleChildren,
            borderRadius: .circular(AleraTokens.radiusSm),
            child: Tooltip(
              message: entry.childrenCollapsed
                  ? 'Show Child Workspaces'
                  : 'Hide Child Workspaces',
              child: Row(
                children: [
                  Text(
                    '${entry.visibleChildCount}',
                    style: Theme.of(context).textTheme.labelSmall,
                  ),
                  Icon(
                    entry.childrenCollapsed
                        ? LucideIcons.chevronDown
                        : LucideIcons.chevronUp,
                    size: AleraWebTokens.iconMd,
                    color: AleraTokens.foregroundMuted,
                  ),
                ],
              ),
            ),
          ),
      ],
    );
  }
}
