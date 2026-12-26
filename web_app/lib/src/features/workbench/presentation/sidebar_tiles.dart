import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/hover_builder.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The header of a collapsible group: Pinned, All, a section or a project.
class const SidebarGroupTile({
  super.key,
  required final IconData icon,
  required final String label,
  required final int count,
  required final bool expanded,
  required final VoidCallback onToggle,

  /// Shown before the count, as the Agents of a collapsed project are.
  final List<Widget> badges = const [],

  /// Null for a group nothing can be added to.
  final VoidCallback? onCreate,
  final ValueChanged<Offset>? onContextMenu,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    return Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: AleraTokens.space8,
        vertical: AleraTokens.space2,
      ),
      child: HoverBuilder(
        builder: (context, hovered) => InkWell(
          onTap: onToggle,
          onSecondaryTapDown: onContextMenu == null
              ? null
              : (tap) => onContextMenu!(tap.globalPosition),
          borderRadius: .circular(AleraTokens.radiusLg),
          child: AnimatedContainer(
            duration: AleraTokens.durationFast,
            height: AleraTokens.space32,
            padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space8),
            decoration: BoxDecoration(
              color: hovered ? AleraTokens.surface : Colors.transparent,
              borderRadius: .circular(AleraTokens.radiusLg),
            ),
            child: Row(
              spacing: AleraTokens.space6,
              children: [
                Icon(
                  icon,
                  size: AleraWebTokens.iconMd,
                  color: AleraTokens.foregroundMuted,
                ),
                Expanded(
                  child: Text(
                    label,
                    maxLines: 1,
                    overflow: .ellipsis,
                    style: text.labelLarge?.copyWith(
                      color: hovered
                          ? AleraTokens.foreground
                          : AleraTokens.foregroundMuted,
                      fontWeight: .w600,
                    ),
                  ),
                ),
                ...badges,
                Text(
                  '$count',
                  style: text.labelSmall?.copyWith(
                    color: AleraTokens.foregroundFaint,
                  ),
                ),
                Icon(
                  expanded ? LucideIcons.chevronUp : LucideIcons.chevronDown,
                  size: AleraWebTokens.iconMd,
                  color: AleraTokens.foregroundMuted,
                ),
                if (onCreate != null)
                  IconAction(
                    tooltip: 'New Workspace in This Project',
                    icon: LucideIcons.plus,
                    size: AleraTokens.space24,
                    iconSize: AleraWebTokens.iconMd,
                    onPressed: onCreate,
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// An Agent running in the workspace above it.
class const SidebarAgentTile({
  super.key,
  required final AgentPresenceSummary agent,
  required final bool active,
  required final VoidCallback onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final prompt = agent.prompt.trim();
    final title = prompt.isEmpty
        ? agentRunStateLabel(agent)
        : prompt.split('\n').first;
    return Padding(
      padding: const EdgeInsets.only(
        left: AleraTokens.space20,
        right: AleraTokens.space4,
      ),
      child: HoverBuilder(
        builder: (context, hovered) => InkWell(
          onTap: onTap,
          borderRadius: .circular(AleraTokens.radiusSm),
          child: Container(
            padding: const EdgeInsets.symmetric(
              horizontal: AleraTokens.space6,
              vertical: AleraTokens.space4,
            ),
            decoration: BoxDecoration(
              color: active
                  ? AleraTokens.accentSubtle
                  : hovered
                  ? AleraTokens.surface
                  : Colors.transparent,
              borderRadius: .circular(AleraTokens.radiusSm),
            ),
            child: Row(
              spacing: AleraTokens.space6,
              children: [
                AgentRunStateIndicator(status: agent, size: AleraTokens.iconSm),
                AgentIdentityIcon(
                  agentType: agent.agentType,
                  size: AleraWebTokens.iconMd,
                  color: active
                      ? AleraTokens.foreground
                      : AleraTokens.foregroundMuted,
                  assetPackage: 'alera_mobile',
                ),
                Expanded(
                  child: Text(
                    title,
                    maxLines: 1,
                    overflow: .ellipsis,
                    style: Theme.of(context).textTheme.labelSmall?.copyWith(
                      color: active
                          ? AleraTokens.foreground
                          : AleraTokens.foregroundMuted,
                      fontWeight: active ? .w600 : .w500,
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
}
