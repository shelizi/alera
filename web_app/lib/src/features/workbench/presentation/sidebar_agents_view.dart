import 'package:alera_management_ui/alera_management_ui.dart'
    show ManagementSpinner;
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/context_menu.dart';
import 'package:alera_web/src/app/hover_builder.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/app/touch_device.dart';
import 'package:alera_web/src/features/workbench/application/sidebar_agents.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:alera_web/src/features/workbench/presentation/path_drag.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

const _tooltipSize = BoxConstraints(maxWidth: AleraWebTokens.tooltipMaxWidth);

/// The sign for what an Agent is doing: turning while it works.
class const SidebarAgentGlyph({
  super.key,
  required final SidebarAgentState state,
  final double size = 11,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final (icon, color) = switch (state) {
      .working => (null, AleraTokens.warning),
      .waiting => (LucideIcons.bellRing, AleraTokens.warning),
      .blocked => (LucideIcons.bellRing, AleraTokens.error),
      .interrupted => (LucideIcons.circleX, AleraTokens.error),
      .doneUnread => (LucideIcons.circleCheck, AleraTokens.warning),
      .done => (LucideIcons.circleCheck, AleraTokens.success),
      .unknown => (LucideIcons.circleDashed, AleraTokens.foregroundMuted),
    };
    return SizedBox.square(
      dimension: size,
      child: Center(
        child: icon == null
            ? SizedBox.square(
                dimension: size - AleraTokens.space2,
                child: ManagementSpinner.indeterminate(
                  size: size - AleraTokens.space2,
                  strokeWidth: AleraWebTokens.strokeThin,
                  color: color,
                ),
              )
            : Icon(icon, size: size, color: color),
      ),
    );
  }
}

/// How many Agents of a project are in each state.
class const SidebarAgentCounts({
  super.key,
  required final Map<SidebarAgentState, int> counts,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Row(
    mainAxisSize: .min,
    spacing: AleraTokens.space6,
    children: [
      for (final MapEntry(key: state, value: count) in counts.entries)
        Tooltip(
          message: '$count ${context.tr(state.label)}',
          child: Row(
            mainAxisSize: .min,
            spacing: AleraTokens.space2,
            children: [
              SidebarAgentGlyph(state: state),
              Text(
                '$count',
                style: Theme.of(context).textTheme.labelSmall?.copyWith(
                  color: AleraTokens.foregroundMuted,
                  fontWeight: .w600,
                ),
              ),
            ],
          ),
        ),
    ],
  );
}

/// The Agents of a workspace: one icon each with the list below when
/// [expanded], or only the list with [asList].
class const SidebarAgents({
  super.key,
  required final List<SidebarAgent> agents,
  required final String? activeTabId,
  required final bool asList,
  required final bool expanded,
  required final VoidCallback onToggle,
  required final ValueChanged<String> onOpen,
  required final ValueChanged<String> onClose,

  /// What the group chat is told when the Agent in a tab is dragged there.
  required final PlaceDrag Function(String tabId) dragOf,
}) extends StatelessWidget {
  Widget _draggable(BuildContext context, SidebarAgent agent, Widget child) =>
      DragSource(
        key: ValueKey(agent.tabId),
        data: dragOf(agent.tabId),
        label: agent.description(context.tr),
        icon: LucideIcons.bot,
        child: child,
      );

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: .stretch,
    children: [
      if (!asList) ...[
        const SizedBox(height: AleraTokens.space2),
        Row(
          crossAxisAlignment: .start,
          children: [
            Expanded(
              child: Wrap(
                spacing: AleraTokens.space2,
                runSpacing: AleraTokens.space2,
                children: [
                  for (final agent in agents)
                    _draggable(
                      context,
                      agent,
                      _AgentIcon(
                        agent: agent,
                        active: agent.tabId == activeTabId,
                        onTap: () => onOpen(agent.tabId),
                        onClose: () => onClose(agent.tabId),
                      ),
                    ),
                ],
              ),
            ),
            IconAction(
              tooltip: expanded ? 'Hide Agent Runs' : 'Show Agent Runs',
              icon: expanded ? LucideIcons.chevronUp : LucideIcons.chevronDown,
              size: AleraTokens.space24,
              iconSize: AleraTokens.iconSm,
              onPressed: onToggle,
            ),
          ],
        ),
      ],
      if (asList || expanded) ...[
        const SizedBox(height: AleraTokens.space4),
        for (final agent in agents)
          _draggable(
            context,
            agent,
            _AgentLine(
              agent: agent,
              active: agent.tabId == activeTabId,
              onTap: () => onOpen(agent.tabId),
              onClose: () => onClose(agent.tabId),
            ),
          ),
      ],
    ],
  );
}

class const _AgentIcon({
  required final SidebarAgent agent,
  required final bool active,
  required final VoidCallback onTap,
  required final VoidCallback onClose,
}) extends StatelessWidget {
  static const _badge = 10.0;

  void _showMenu(BuildContext context, Offset position) => showContextMenu(
    context,
    position,
    [.new(label: 'Close Terminal', icon: LucideIcons.x, onSelected: onClose)],
  );

  @override
  Widget build(BuildContext context) => Tooltip(
    message: agent.tooltip(context.tr),
    constraints: _tooltipSize,
    child: Semantics(
      button: true,
      selected: active,
      child: Material(
        color: active ? AleraTokens.accentSubtle : Colors.transparent,
        borderRadius: .circular(AleraTokens.radiusSm),
        child: HoldForMenu(
          onMenu: (position) => _showMenu(context, position),
          child: InkWell(
            onTap: onTap,
            onSecondaryTapDown: (tap) => _showMenu(context, tap.globalPosition),
            borderRadius: .circular(AleraTokens.radiusSm),
            child: SizedBox.square(
              dimension: AleraTokens.space24,
              child: Stack(
                alignment: .center,
                children: [
                  AgentIdentityIcon(
                    agentType: agent.presence.agentType,
                    size: AleraWebTokens.iconMd,
                    color: active
                        ? AleraTokens.foreground
                        : AleraTokens.foregroundMuted,
                    showTooltip: false,
                    assetPackage: 'alera_mobile',
                  ),
                  // A result that was seen needs nothing, so it has no sign.
                  if (agent.state != .done)
                    Positioned(
                      right: 0,
                      bottom: 0,
                      child: DecoratedBox(
                        decoration: const BoxDecoration(
                          color: AleraTokens.surface,
                          shape: .circle,
                        ),
                        child: SidebarAgentGlyph(
                          state: agent.state,
                          size: _badge,
                        ),
                      ),
                    ),
                ],
              ),
            ),
          ),
        ),
      ),
    ),
  );
}

class const _AgentLine({
  required final SidebarAgent agent,
  required final bool active,
  required final VoidCallback onTap,
  required final VoidCallback onClose,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => HoverBuilder(
    builder: (context, hovered) => InkWell(
      onTap: onTap,
      borderRadius: .circular(AleraTokens.radiusSm),
      child: AnimatedContainer(
        duration: AleraTokens.durationFast,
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
          children: [
            Expanded(
              child: Tooltip(
                message: agent.tooltip(context.tr),
                constraints: _tooltipSize,
                child: Row(
                  spacing: AleraTokens.space6,
                  children: [
                    SidebarAgentGlyph(
                      state: agent.state,
                      size: AleraTokens.iconSm,
                    ),
                    AgentIdentityIcon(
                      agentType: agent.presence.agentType,
                      size: AleraWebTokens.iconMd,
                      color: active
                          ? AleraTokens.foreground
                          : AleraTokens.foregroundMuted,
                      showTooltip: false,
                      assetPackage: 'alera_mobile',
                    ),
                    Expanded(
                      child: Text(
                        agent.description(context.tr),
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
            const SizedBox(width: AleraTokens.space4),
            // Its place is kept, so that pointing at the line moves no text.
            Visibility(
              visible: hovered || active,
              maintainSize: true,
              maintainAnimation: true,
              maintainState: true,
              child: IconAction(
                tooltip: 'Close Terminal',
                icon: LucideIcons.x,
                size: AleraTokens.space20,
                iconSize: AleraTokens.iconSm,
                onPressed: onClose,
              ),
            ),
          ],
        ),
      ),
    ),
  );
}
