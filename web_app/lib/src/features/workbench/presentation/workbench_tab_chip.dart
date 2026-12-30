import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/app/touch_device.dart';
import 'package:alera_web/src/features/workbench/application/sidebar_agents.dart';
import 'package:alera_web/src/features/workbench/domain/pane_layout.dart';
import 'package:alera_web/src/features/workbench/presentation/file_icon.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// What a chip in the tab strip shows.
class const WorkbenchTab({
  /// Tells it from the others, also after a reload.
  required final String key,
  required final WorkbenchItem item,
  required final String title,
  required final bool pinned,

  /// The terminal behind it, or null for a file.
  final WorkspaceTabSummary? terminal,
  final SidebarAgent? agent,

  /// The next file opened takes its place.
  final bool preview = false,
}) {
  String tooltip(Translate tr) =>
      agent?.tooltip(tr) ??
      switch (item.document) {
        final document? when document.isOneFile => document.path,
        _ => title,
      };
}

/// One tab, drawn as in the desktop's tab strip. It can be dragged to another
/// place in a strip, or onto a pane.
class const WorkbenchTabChip({
  super.key,
  required final WorkbenchTab tab,

  /// The one its pane shows.
  required final bool active,
  required final VoidCallback onSelect,

  /// Null while the Host is busy with another tab.
  required final VoidCallback? onClose,
  required final ValueChanged<Offset> onContextMenu,
}) extends StatelessWidget {
  static const _dotSize = 6.0;
  static const _draggedOpacity = 0.45;

  @override
  Widget build(BuildContext context) {
    final chip = HoldForMenu(
      onMenu: onContextMenu,
      child: GestureDetector(
        onSecondaryTapDown: (tap) => onContextMenu(tap.globalPosition),
        onTertiaryTapUp: (_) => onClose?.call(),
        child: _chip(context),
      ),
    );
    // A finger scrolls the strip.
    if (isTouchDevice) return chip;
    return Draggable<WorkbenchTab>(
      data: tab,
      dragAnchorStrategy: pointerDragAnchorStrategy,
      feedback: _feedback(context),
      childWhenDragging: Opacity(opacity: _draggedOpacity, child: chip),
      child: chip,
    );
  }

  Widget _icon(Color color) {
    if (tab.agent case final agent?) {
      return AgentIdentityIcon(
        agentType: agent.presence.agentType,
        size: AleraTokens.iconSm,
        color: color,
        showTooltip: false,
        assetPackage: 'alera_mobile',
      );
    }
    final document = tab.item.document;
    return document != null && document.isFile
        ? FileIcon(path: document.path, size: AleraTokens.iconSm)
        : Icon(
            switch (document) {
              null => LucideIcons.squareTerminal,
              _ when document.history => LucideIcons.gitGraph,
              _ when document.review != null => LucideIcons.gitPullRequest,
              _ when document.isComparison => LucideIcons.gitCompareArrows,
              _ when document.isWholeCommit => LucideIcons.gitCommitHorizontal,
              _ => LucideIcons.gitBranch,
            },
            size: AleraTokens.iconSm,
            color: color,
          );
  }

  Widget _chip(BuildContext context) {
    final color = active ? AleraTokens.foreground : AleraTokens.foregroundMuted;
    final radius = BorderRadius.circular(AleraTokens.radiusMd);
    final agent = tab.agent;
    return Material(
      color: active ? AleraTokens.surfaceElevated : AleraTokens.surface,
      shape: RoundedRectangleBorder(
        borderRadius: radius,
        side: BorderSide(
          color: active ? AleraTokens.border : AleraTokens.borderSubtle,
        ),
      ),
      child: InkWell(
        onTap: onSelect,
        borderRadius: radius,
        child: Padding(
          padding: isTouchDevice
              ? const EdgeInsets.symmetric(horizontal: AleraTokens.space8)
              : const EdgeInsets.all(AleraTokens.space6),
          child: Tooltip(
            message: tab.tooltip(context.tr),
            constraints: const BoxConstraints(
              maxWidth: AleraWebTokens.tooltipMaxWidth,
            ),
            child: SizedBox(
              height: isTouchDevice ? AleraTokens.space32 : null,
              child: Row(
                mainAxisSize: .min,
                spacing: AleraTokens.space4,
                children: [
                  _icon(color),
                  SizedBox.square(
                    dimension: _dotSize,
                    child: agent == null
                        ? null
                        : AleraStatusDot(
                            active: true,
                            size: _dotSize,
                            color: _dotColor(agent.state),
                          ),
                  ),
                  ConstrainedBox(
                    constraints: BoxConstraints(
                      maxWidth: isTouchDevice
                          ? AleraWebTokens.touchTabTitleWidth
                          : tab.terminal != null && agent == null
                          ? AleraTokens.tabTitleMaxWidthTerminal
                          : AleraTokens.tabTitleMaxWidthEditor,
                    ),
                    child: Text(
                      tab.title,
                      maxLines: 1,
                      softWrap: false,
                      overflow: .ellipsis,
                      style: Theme.of(context).textTheme.bodySmall?.copyWith(
                        color: color,
                        fontStyle: tab.preview ? .italic : null,
                      ),
                    ),
                  ),
                  if (tab.pinned)
                    Icon(
                      LucideIcons.pin,
                      semanticLabel: context.tr('Pinned Tab'),
                      size: AleraTokens.iconSm,
                      color: AleraTokens.foregroundMuted,
                    ),
                  // Only where it was looked at first, so that no finger closes
                  // a tab it meant to open.
                  if (!isTouchDevice || active)
                    InkWell(
                      onTap: onClose,
                      borderRadius: .circular(AleraTokens.radiusSm),
                      child: Padding(
                        padding: EdgeInsets.all(
                          isTouchDevice
                              ? AleraTokens.space6
                              : AleraTokens.space2,
                        ),
                        child: Icon(
                          LucideIcons.x,
                          semanticLabel: context.tr('Close Tab'),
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
      ),
    );
  }

  /// A result nobody has seen stands out from one that was read.
  static Color _dotColor(SidebarAgentState state) => switch (state) {
    .waiting || .doneUnread => AleraTokens.warning,
    .blocked => AleraTokens.error,
    .working => AleraTokens.info,
    .interrupted || .done => AleraTokens.success,
    .unknown => AleraTokens.foregroundMuted,
  };

  Widget _feedback(BuildContext context) => Material(
    color: AleraTokens.surfaceElevated,
    shape: RoundedRectangleBorder(
      borderRadius: .circular(AleraTokens.radiusMd),
      side: const BorderSide(color: AleraTokens.border),
    ),
    child: Container(
      constraints: const BoxConstraints(
        maxWidth: AleraWebTokens.contextMenuWidth,
      ),
      padding: const EdgeInsets.symmetric(
        horizontal: AleraTokens.space8,
        vertical: AleraTokens.space6,
      ),
      child: Row(
        mainAxisSize: .min,
        spacing: AleraTokens.space8,
        children: [
          _icon(AleraTokens.foreground),
          Flexible(
            child: Text(
              tab.title,
              maxLines: 1,
              overflow: .ellipsis,
              style: Theme.of(context).textTheme.bodySmall,
            ),
          ),
        ],
      ),
    ),
  );
}
