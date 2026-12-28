import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/hover_builder.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/app/touch_device.dart';
import 'package:alera_web/src/features/workbench/application/sidebar_row.dart';
import 'package:alera_web/src/features/workbench/presentation/highlighted_text.dart';
import 'package:alera_web/src/features/workbench/presentation/path_drag.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// A workspace in the sidebar, with its Agents below it.
class const WorkspaceRow({
  super.key,
  required final SidebarWorkspaceRow row,
  required final String query,
  required final bool active,

  /// Null without Agents.
  required final Widget? agents,
  required final VoidCallback onOpen,
  required final VoidCallback onToggleChildren,
  required final ValueChanged<Offset> onContextMenu,
}) extends StatelessWidget {
  static const _maxIndent = 4;

  @override
  Widget build(BuildContext context) {
    final indent = row.indent > _maxIndent ? _maxIndent : row.indent;
    final radius = BorderRadius.circular(AleraTokens.radiusLg);
    return Padding(
      padding: EdgeInsets.fromLTRB(
        AleraTokens.space8 + AleraTokens.space12 * indent,
        AleraTokens.space2,
        AleraTokens.space8,
        AleraTokens.space2,
      ),
      child: HoverBuilder(
        builder: (context, hovered) => HoldForMenu(
          onMenu: onContextMenu,
          child: InkWell(
            onTap: onOpen,
            onSecondaryTapDown: (tap) => onContextMenu(tap.globalPosition),
            borderRadius: radius,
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
                borderRadius: radius,
              ),
              // Takes no room, so that selecting a row does not move its text.
              foregroundDecoration: BoxDecoration(
                border: active
                    ? .all(
                        color: AleraTokens.accent,
                        width: AleraWebTokens.strokeThin,
                      )
                    : null,
                borderRadius: radius,
              ),
              child: Column(
                crossAxisAlignment: .stretch,
                children: [
                  _title(context),
                  if (agents case final agents?)
                    Padding(
                      padding: const EdgeInsets.only(left: AleraTokens.space20),
                      child: agents,
                    ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _title(BuildContext context) {
    final workspace = row.workspace;
    final entry = row.entry;
    final text = Theme.of(context).textTheme;
    final small = text.labelSmall?.copyWith(
      color: AleraTokens.foregroundMuted,
      fontWeight: .w600,
    );
    Widget icon(IconData icon) => Icon(
      icon,
      size: AleraTokens.iconSm,
      color: AleraTokens.foregroundMuted,
    );
    Widget sign(IconData glyph, String tooltip, {int? count}) => Tooltip(
      message: tooltip,
      child: Row(
        mainAxisSize: .min,
        spacing: AleraTokens.space2,
        children: [
          icon(glyph),
          if (count != null) Text('$count', style: small),
        ],
      ),
    );
    final tags = workspace.tagNames;
    final urgent = groupWorkspaceAgentRuns([
      for (final agent in row.agents) agent.presence,
    ]).firstOrNull?.runs.first;
    return Row(
      children: [
        SizedBox.square(
          dimension: AleraWebTokens.iconMd,
          child: Center(
            child: urgent == null
                ? AleraStatusDot(active: active || row.hasTerminals)
                : AgentRunStateIndicator(status: urgent),
          ),
        ),
        const SizedBox(width: AleraTokens.space8),
        Expanded(
          child: Row(
            spacing: AleraTokens.space6,
            children: [
              Flexible(
                child: DragSource(
                  data: WorkspaceDrag(
                    workspace.path,
                    place: (
                      projectId: workspace.projectId,
                      workspaceId: workspace.id,
                      tabId: null,
                    ),
                  ),
                  label: workspace.name,
                  icon: LucideIcons.folder,
                  child: HighlightedText(
                    workspace.name,
                    query: query,
                    style: text.bodyMedium?.copyWith(
                      color: workspace.isArchived
                          ? AleraTokens.foregroundMuted
                          : AleraTokens.foreground,
                      fontWeight: .w600,
                    ),
                  ),
                ),
              ),
              if (row.showProject)
                sign(LucideIcons.folderGit2, row.project.name),
              if (workspace.isMain)
                sign(LucideIcons.house, context.tr('Default workspace')),
              if (workspace.isPinned)
                sign(LucideIcons.pin, context.tr('Pinned workspace')),
              sign(
                LucideIcons.gitBranch,
                workspace.branch ??
                    (row.project.supportsLinkedWorkspaces
                        ? context.tr('Git Repository')
                        : context.tr('Local Folder')),
              ),
              if (tags.isNotEmpty)
                sign(LucideIcons.tag, tags.join(', '), count: tags.length),
            ],
          ),
        ),
        if (entry.hasVisibleChildren) ...[
          const SizedBox(width: AleraTokens.space8),
          Tooltip(
            message: entry.childrenCollapsed
                ? context.tr('Show Child Workspaces')
                : context.tr('Hide Child Workspaces'),
            child: InkWell(
              onTap: onToggleChildren,
              borderRadius: .circular(AleraTokens.radiusSm),
              child: Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: AleraTokens.space4,
                  vertical: AleraTokens.space2,
                ),
                child: Row(
                  mainAxisSize: .min,
                  spacing: AleraTokens.space2,
                  children: [
                    icon(LucideIcons.workflow),
                    Text('${entry.visibleChildCount}', style: small),
                    icon(
                      entry.childrenCollapsed
                          ? LucideIcons.chevronRight
                          : LucideIcons.chevronDown,
                    ),
                  ],
                ),
              ),
            ),
          ),
        ],
      ],
    );
  }
}
