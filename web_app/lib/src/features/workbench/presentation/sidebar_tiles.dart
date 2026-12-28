import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/hover_builder.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/app/touch_device.dart';
import 'package:alera_web/src/features/workbench/application/sidebar_agents.dart';
import 'package:alera_web/src/features/workbench/presentation/highlighted_text.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:alera_web/src/features/workbench/presentation/sidebar_agents_view.dart';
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
  final String query = '',
  final int indent = 0,

  /// Draws a line above, at the end of the group before.
  final bool divided = false,
  final Map<SidebarAgentState, int> agents = const {},

  /// Null for a group nothing can be added to.
  final VoidCallback? onCreate,
  final ValueChanged<Offset>? onContextMenu,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    final tile = Padding(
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
            onTap: onToggle,
            onSecondaryTapDown: onContextMenu == null
                ? null
                : (tap) => onContextMenu!(tap.globalPosition),
            borderRadius: .circular(AleraTokens.radiusLg),
            child: AnimatedContainer(
              duration: AleraTokens.durationFast,
              padding: const EdgeInsets.symmetric(
                horizontal: AleraTokens.space8,
                vertical: AleraTokens.space6,
              ),
              decoration: BoxDecoration(
                color: hovered ? AleraTokens.surface : Colors.transparent,
                borderRadius: .circular(AleraTokens.radiusLg),
              ),
              child: Row(
                children: [
                  Icon(
                    icon,
                    size: AleraWebTokens.iconMd,
                    color: AleraTokens.foregroundMuted,
                  ),
                  const SizedBox(width: AleraTokens.space6),
                  Expanded(
                    child: HighlightedText(
                      label,
                      query: query,
                      style: text.labelLarge?.copyWith(
                        color: hovered
                            ? AleraTokens.foreground
                            : AleraTokens.foregroundMuted,
                        fontWeight: .w600,
                      ),
                    ),
                  ),
                  const SizedBox(width: AleraTokens.space6),
                  if (agents.isNotEmpty) ...[
                    SidebarAgentCounts(counts: agents),
                    const SizedBox(width: AleraTokens.space6),
                  ],
                  Text(
                    '$count',
                    style: text.labelSmall?.copyWith(
                      color: AleraTokens.foregroundFaint,
                      fontWeight: .w500,
                    ),
                  ),
                  const SizedBox(width: AleraTokens.space4),
                  Icon(
                    expanded ? LucideIcons.chevronUp : LucideIcons.chevronDown,
                    size: AleraWebTokens.iconMd,
                    color: AleraTokens.foregroundMuted,
                  ),
                  if (onCreate != null) ...[
                    const SizedBox(width: AleraTokens.space2),
                    IconAction(
                      tooltip: 'New Workspace in This Project',
                      icon: LucideIcons.plus,
                      size: AleraTokens.space24,
                      iconSize: AleraWebTokens.iconMd,
                      onPressed: onCreate,
                    ),
                  ],
                ],
              ),
            ),
          ),
        ),
      ),
    );
    if (!divided) return tile;
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        const Divider(height: 1, color: AleraTokens.borderSubtle),
        tile,
      ],
    );
  }
}
