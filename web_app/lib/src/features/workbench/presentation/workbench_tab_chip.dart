import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/domain/pane_layout.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// What a chip in the tab strip shows.
class const WorkbenchTab({
  /// Tells it from the others, also after a reload.
  required final String key,
  required final WorkbenchItem item,
  required final String title,
  required final String tooltip,
  required final bool pinned,

  /// The terminal behind it, or null for a file.
  final WorkspaceTabSummary? terminal,
  final AgentPresenceSummary? agent,

  /// The Agent that finished without anyone having looked.
  final bool unread = false,
  final IconData icon = LucideIcons.squareTerminal,
});

/// One tab, drawn as in the desktop's tab strip. It can be dragged onto another
/// tab to change the order, or onto a pane to show it there.
class const WorkbenchTabChip({
  super.key,
  required final WorkbenchTab tab,

  /// Shown in the pane the user works in.
  required final bool active,

  /// Shown in another pane.
  required final bool visible,
  required final VoidCallback onSelect,

  /// Null while the Host is busy with another tab.
  required final VoidCallback? onClose,
  required final ValueChanged<Offset> onContextMenu,
  required final ValueChanged<WorkbenchTab> onDrop,
}) extends StatelessWidget {
  static const _tooltipWidth = 480.0;

  @override
  Widget build(BuildContext context) => DragTarget<WorkbenchTab>(
    onWillAcceptWithDetails: (drag) => drag.data.key != tab.key,
    onAcceptWithDetails: (drag) => onDrop(drag.data),
    builder: (context, dropping, _) => Draggable<WorkbenchTab>(
      data: tab,
      dragAnchorStrategy: pointerDragAnchorStrategy,
      feedback: Material(
        color: AleraTokens.surfaceElevated,
        borderRadius: .circular(AleraTokens.radiusMd),
        child: Padding(
          padding: const EdgeInsets.all(AleraTokens.space6),
          child: Text(tab.title, style: Theme.of(context).textTheme.bodySmall),
        ),
      ),
      child: GestureDetector(
        onSecondaryTapDown: (tap) => onContextMenu(tap.globalPosition),
        onTertiaryTapUp: (_) => onClose?.call(),
        child: _chip(context, dropping: dropping.isNotEmpty),
      ),
    ),
  );

  Widget _chip(BuildContext context, {required bool dropping}) {
    final color = active ? AleraTokens.foreground : AleraTokens.foregroundMuted;
    final agent = tab.agent;
    return Material(
      color: active ? AleraTokens.surfaceElevated : AleraTokens.surface,
      shape: RoundedRectangleBorder(
        borderRadius: .circular(AleraTokens.radiusMd),
        side: BorderSide(
          color: dropping
              ? AleraTokens.accent
              : active || visible
              ? AleraTokens.border
              : AleraTokens.borderSubtle,
        ),
      ),
      child: InkWell(
        onTap: onSelect,
        borderRadius: .circular(AleraTokens.radiusMd),
        child: Padding(
          padding: const EdgeInsets.all(AleraTokens.space6),
          child: Tooltip(
            message: tab.tooltip,
            constraints: const BoxConstraints(maxWidth: _tooltipWidth),
            child: Row(
              mainAxisSize: .min,
              spacing: AleraTokens.space6,
              children: [
                if (agent == null)
                  Icon(tab.icon, size: AleraWebTokens.iconMd, color: color)
                else ...[
                  AgentIdentityIcon(
                    agentType: agent.agentType,
                    size: AleraWebTokens.iconMd,
                    color: color,
                    showTooltip: false,
                    assetPackage: 'alera_mobile',
                  ),
                  AgentRunStateIndicator(
                    status: agent,
                    size: AleraTokens.iconSm,
                  ),
                ],
                if (tab.unread) const AleraStatusDot(active: true),
                ConstrainedBox(
                  constraints: BoxConstraints(
                    maxWidth: tab.terminal != null && agent == null
                        ? AleraTokens.tabTitleMaxWidthTerminal
                        : AleraTokens.tabTitleMaxWidthEditor,
                  ),
                  child: Text(
                    tab.title,
                    maxLines: 1,
                    softWrap: false,
                    overflow: .ellipsis,
                    style: Theme.of(context).textTheme.bodySmall
                        ?.copyWith(color: color),
                  ),
                ),
                if (tab.pinned)
                  const Icon(
                    LucideIcons.pin,
                    size: AleraTokens.iconSm,
                    color: AleraTokens.foregroundMuted,
                  ),
                InkWell(
                  onTap: onClose,
                  borderRadius: .circular(AleraTokens.radiusSm),
                  child: const Padding(
                    padding: EdgeInsets.all(AleraTokens.space2),
                    child: Icon(
                      LucideIcons.x,
                      semanticLabel: 'Close Tab',
                      size: AleraTokens.iconSm,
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
}
