import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_existing_tabs.dart';
import 'package:alera_mobile/src/features/workbench/presentation/agent_identity_icon.dart';
import 'package:alera_mobile/src/features/workbench/presentation/agent_run_state_indicator.dart';
import 'package:flutter/material.dart';

/// The menu entries for the tab of a row, whether an Agent runs in it or not.
enum MobileTabAction { openAgent, close }

List<PopupMenuEntry<Object>> mobileTabActionItems({
  required bool canOpenAgent,
}) => [
  if (canOpenAgent)
    const PopupMenuItem(
      value: MobileTabAction.openAgent,
      child: MobileText('Open Agent in This Worktree'),
    ),
  const PopupMenuItem(
    value: MobileTabAction.close,
    child: MobileText('Close Tab'),
  ),
];

/// One terminal in a list of terminals of several worktrees.
class const MobileExistingTabRow({
  super.key,
  required final MobileExistingTabEntry entry,
  required final VoidCallback? onOpen,

  /// Null for a list that only opens.
  final ValueChanged<MobileTabAction>? onAction,
  final bool canOpenAgent = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context).textTheme;
    final agent = entry.agent;
    return InkWell(
      onTap: onOpen,
      child: Padding(
        // Aligned with the rows of Agents, which have a mark in front.
        padding: const EdgeInsets.only(
          left: AleraTokens.space12 + AleraTokens.space16,
          top: AleraTokens.space6,
          bottom: AleraTokens.space6,
        ),
        child: Row(
          children: [
            if (agent == null)
              const Icon(
                Icons.terminal,
                size: AleraTokens.space20,
                color: AleraTokens.foregroundMuted,
              )
            else
              AgentIdentityIcon(
                agentType: agent.agentType,
                size: AleraTokens.space20,
              ),
            const SizedBox(width: AleraTokens.space12),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    entry.tab.displayTitle,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: theme.bodyMedium,
                  ),
                  Text(
                    '${entry.projectName} / ${entry.workspace.name}',
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: theme.bodySmall?.copyWith(
                      color: AleraTokens.foregroundMuted,
                    ),
                  ),
                ],
              ),
            ),
            if (agent != null) AgentRunStateIndicator(status: agent),
            if (onAction case final act?)
              PopupMenuButton<Object>(
                key: ValueKey('existing-tab-actions-${entry.tab.id}'),
                tooltip: mobileText(context, 'Tab Actions'),
                enabled: onOpen != null,
                onSelected: (value) => act(value as MobileTabAction),
                itemBuilder: (_) =>
                    mobileTabActionItems(canOpenAgent: canOpenAgent),
              )
            else
              const SizedBox.square(
                dimension: AleraTokens.minTapTarget,
                child: Icon(AleraIcons.chevronRight),
              ),
          ],
        ),
      ),
    );
  }
}
