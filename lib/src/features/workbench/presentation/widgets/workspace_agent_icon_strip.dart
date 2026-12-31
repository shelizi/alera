import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/feedback/alera_scrollable_tooltip.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/agent_status/presentation/agent_identity_icon.dart';
import 'package:alera/src/features/workbench/application/workspace_agent_run_groups.dart';
import 'package:alera/src/features/workbench/presentation/widgets/workspace_agent_group_glyph.dart';
import 'package:flutter/material.dart';

/// One agent run shown as an icon in [WorkspaceAgentIconStrip].
class const WorkspaceAgentIconStripItem({
  required final String id,
  required final AgentType agentType,

  /// Null when the Agent reports no status.
  required final WorkspaceAgentGroupKind? kind,
  required final bool active,
  required final String tooltip,
  required final VoidCallback onTap,
  required final ValueChanged<Offset> onSecondaryTap,
});

/// Every agent run of a workspace as one icon each, wrapping onto as many
/// lines as the sidebar width needs. The trailing chevron toggles the detailed
/// per-agent rows below.
class const WorkspaceAgentIconStrip({
  super.key,
  required final List<WorkspaceAgentIconStripItem> items,
  required final bool expanded,
  required final VoidCallback onToggle,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Row(
      crossAxisAlignment: .start,
      children: <Widget>[
        Expanded(
          child: Wrap(
            spacing: AleraTokens.space2,
            runSpacing: AleraTokens.space2,
            children: <Widget>[
              for (final item in items)
                _AgentIconButton(key: ValueKey<String>(item.id), item: item),
            ],
          ),
        ),
        Tooltip(
          message: context.tr(expanded ? 'Hide Agent Runs' : 'Show Agent Runs'),
          child: InkWell(
            onTap: onToggle,
            mouseCursor: SystemMouseCursors.click,
            borderRadius: .circular(AleraTokens.radiusSm),
            child: SizedBox.square(
              dimension: _AgentIconButton.extent,
              child: Icon(
                expanded ? AleraIcons.chevronUp : AleraIcons.chevronDown,
                size: 12,
                color: AleraTokens.foregroundMuted,
              ),
            ),
          ),
        ),
      ],
    );
  }
}

class const _AgentIconButton({
  super.key,
  required final WorkspaceAgentIconStripItem item,
}) extends StatelessWidget {
  static const double extent = AleraTokens.space24;
  static const double _badgeExtent = 10;

  @override
  Widget build(BuildContext context) {
    return AleraScrollableTooltip(
      message: item.tooltip,
      child: Semantics(
        button: true,
        selected: item.active,
        child: GestureDetector(
          onSecondaryTapDown: (details) =>
              item.onSecondaryTap(details.globalPosition),
          child: Material(
            color: item.active ? AleraTokens.accentSubtle : Colors.transparent,
            borderRadius: .circular(AleraTokens.radiusSm),
            child: InkWell(
              onTap: item.onTap,
              mouseCursor: SystemMouseCursors.click,
              borderRadius: .circular(AleraTokens.radiusSm),
              child: SizedBox.square(
                dimension: extent,
                child: Stack(
                  alignment: .center,
                  children: <Widget>[
                    AgentIdentityIcon(
                      agentType: item.agentType,
                      size: 14,
                      color: item.active
                          ? AleraTokens.foreground
                          : AleraTokens.foregroundMuted,
                      showTooltip: false,
                    ),
                    // An acknowledged completion needs nothing from the user,
                    // so the bare icon is its quiet state.
                    if (item.kind case final kind?
                        when kind != WorkspaceAgentGroupKind.done)
                      Positioned(
                        right: 0,
                        bottom: 0,
                        child: DecoratedBox(
                          decoration: const BoxDecoration(
                            color: AleraTokens.surface,
                            shape: BoxShape.circle,
                          ),
                          child: WorkspaceAgentGroupGlyph(
                            kind: kind,
                            size: _badgeExtent,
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
}
