import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_assignment_card.dart';
import 'management_colors.dart';
import 'management_link_scope.dart';
import 'management_localizations.dart';
import 'management_room_agents_controller.dart';
import 'management_room_board.dart';
import 'management_room_working.dart';

/// What an Agent that is not in the chat says instead of a button.
String? managementRoomAgentProblem(
  ManagementRoomAgent agent,
) => switch (agent.problem) {
  null => null,
  'hooksOff' =>
    'Status Hooks are off for this Agent. Turn them on in Settings to add it.',
  _ => 'This Agent reports no status, so it cannot be added.',
};

/// The Agents of the projects shown, in place of the messages. They are added
/// to the chat here, without going to their tabs.
class ManagementRoomAgentsPanel extends StatefulWidget {
  const ManagementRoomAgentsPanel({
    super.key,
    required this.agents,
    required this.touch,
    required this.canControl,
    required this.onClose,
    this.project,
    this.worktree,
    this.agentIcon,
  });
  final ManagementRoomAgents agents;
  final bool touch;
  final bool canControl;
  final VoidCallback onClose;

  /// Null for all of them.
  final String? project;
  final String? worktree;
  final Widget Function(String provider, double size)? agentIcon;

  @override
  State<ManagementRoomAgentsPanel> createState() =>
      _ManagementRoomAgentsPanelState();
}

class _ManagementRoomAgentsPanelState extends State<ManagementRoomAgentsPanel> {
  @override
  void initState() {
    super.initState();
    widget.agents.addListener(_changed);
  }

  @override
  void didUpdateWidget(ManagementRoomAgentsPanel old) {
    super.didUpdateWidget(old);
    if (identical(old.agents, widget.agents)) return;
    old.agents.removeListener(_changed);
    widget.agents.addListener(_changed);
  }

  @override
  void dispose() {
    widget.agents.removeListener(_changed);
    super.dispose();
  }

  void _changed() {
    if (mounted) setState(() {});
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    final shown = [
      for (final agent in widget.agents.items ?? const <ManagementRoomAgent>[])
        // What works for the chat is listed as work already.
        if (agent.link != ManagementRoomAgentLink.work &&
            (widget.project == null || agent.projectId == widget.project) &&
            (widget.worktree == null || agent.workspaceId == widget.worktree))
          agent,
    ];
    final sections = [
      // Whoever lost its work is what one most likely looks for.
      (
        'Not in the Chat',
        [
          ...shown.where((agent) => !agent.inChat && agent.lost),
          ...shown.where((agent) => !agent.inChat && !agent.lost),
        ],
      ),
      ('In the Chat', [...shown.where((agent) => agent.inChat)]),
    ];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ManagementRoomPanelHeader(
          title: 'Agents in the Chat',
          onClose: widget.onClose,
        ),
        if (widget.agents.error case final error?)
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
            child: ManagementText(
              error,
              style: TextStyle(color: theme.colorScheme.error),
            ),
          ),
        Expanded(
          child: widget.agents.items == null
              ? Center(
                  child: ManagementText(
                    widget.agents.failed
                        ? 'The Agents could not be loaded. Try again.'
                        : 'Loading…',
                    style: muted,
                  ),
                )
              : ListView(
                  key: const Key('management-room-agents'),
                  padding: const EdgeInsets.fromLTRB(12, 0, 12, 12),
                  children: [
                    ManagementText(
                      'An Agent you add tells the chat when it finishes, asks or stops. It stays added when its conversation is resumed.',
                      style: muted,
                    ),
                    for (final (label, agents) in sections)
                      if (agents.isNotEmpty) ...[
                        Padding(
                          padding: const EdgeInsets.only(top: 12, bottom: 4),
                          child: Semantics(
                            header: true,
                            child: ManagementText(
                              label,
                              style: theme.textTheme.labelLarge,
                            ),
                          ),
                        ),
                        for (final agent in agents)
                          _AgentRow(
                            key: ValueKey(
                              'management-room-agent-${agent.tabId}',
                            ),
                            agent: agent,
                            agents: widget.agents,
                            touch: widget.touch,
                            canControl: widget.canControl,
                            icon: widget.agentIcon,
                          ),
                      ],
                    if (shown.isEmpty)
                      Padding(
                        padding: const EdgeInsets.only(top: 24),
                        child: Center(
                          child: ManagementText(
                            'No other Agent is open.',
                            style: muted,
                          ),
                        ),
                      ),
                  ],
                ),
        ),
      ],
    );
  }
}

/// Running Agents that are not in the chat yet, shown below the working list.
class ManagementRoomOtherAgentsSection extends StatelessWidget {
  const ManagementRoomOtherAgentsSection({
    super.key,
    required this.agents,
    required this.items,
    required this.touch,
    required this.canControl,
    this.agentIcon,
  });
  final ManagementRoomAgents agents;
  final List<ManagementRoomAgent> items;
  final bool touch;
  final bool canControl;
  final Widget Function(String provider, double size)? agentIcon;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Column(
      key: const Key('management-room-other-agents'),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(6, 6, 6, 2),
          child: Semantics(
            header: true,
            child: ManagementText(
              'Other Running Agents',
              style: theme.textTheme.labelSmall?.copyWith(
                color: theme.colorScheme.onSurfaceVariant,
              ),
            ),
          ),
        ),
        if (agents.error case final error?)
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
            child: ManagementText(
              error,
              style: theme.textTheme.bodySmall?.copyWith(
                color: theme.colorScheme.error,
              ),
            ),
          ),
        for (final agent in items)
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 6),
            child: _AgentRow(
              key: ValueKey('management-room-other-agent-${agent.tabId}'),
              agent: agent,
              agents: agents,
              touch: touch,
              canControl: canControl,
              icon: agentIcon,
              compact: true,
            ),
          ),
      ],
    );
  }
}

class _AgentRow extends StatelessWidget {
  const _AgentRow({
    super.key,
    required this.agent,
    required this.agents,
    required this.touch,
    required this.canControl,
    required this.icon,
    this.compact = false,
  });
  final ManagementRoomAgent agent;
  final ManagementRoomAgents agents;
  final bool touch;
  final bool canControl;
  final Widget Function(String provider, double size)? icon;
  final bool compact;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    final quotaPause = agent.quotaPause;
    final (state, tint) = switch (agent.state) {
      _ when quotaPause != null => (
        managementQuotaWaitText(context, quotaPause),
        ManagementColors.waiting,
      ),
      _ when agent.closed => ('Tab Closed', null),
      ManagementWorkerActivity.working => ('Working', ManagementColors.working),
      ManagementWorkerActivity.waiting => (
        'Waits for Your Answer',
        ManagementColors.waiting,
      ),
      ManagementWorkerActivity.done => ('Idle', null),
      ManagementWorkerActivity.unknown => ('State Unknown', null),
    };
    final problem = agent.inChat ? null : managementRoomAgentProblem(agent);
    final note = switch (agent) {
      _ when problem != null => problem,
      _ when agent.lost => 'Does Not Report to the Chat',
      _ => null,
    };
    // Shown as they were, and out of reach until the Host is back.
    final busy =
        agents.isChanging(agent.tabId) ||
        ManagementLinkScope.offlineOf(context);
    final buttonStyle = compact
        ? FilledButton.styleFrom(
            visualDensity: VisualDensity.compact,
            padding: const EdgeInsets.symmetric(horizontal: 8),
            minimumSize: Size(0, touch ? 40 : 26),
            tapTargetSize: MaterialTapTargetSize.shrinkWrap,
            textStyle: theme.textTheme.labelMedium,
          )
        : null;
    final action = !canControl || (!agent.canJoin && !agent.followed)
        ? null
        : agent.followed
        ? TextButton(
            onPressed: busy ? null : () => agents.unfollow(agent),
            child: const ManagementText('Remove from Chat'),
          )
        : FilledButton.tonal(
            style: buttonStyle,
            onPressed: busy ? null : () => agents.follow(agent),
            child: const ManagementText('Add to Chat'),
          );
    return ConstrainedBox(
      constraints: BoxConstraints(
        minHeight: compact ? (touch ? 48 : 36) : (touch ? 56 : 44),
      ),
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: 4),
        child: Row(
          children: [
            icon?.call(agent.agentType, 18) ??
                const Icon(Icons.smart_toy_outlined, size: 18),
            const SizedBox(width: 10),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                mainAxisSize: MainAxisSize.min,
                children: [
                  Text(
                    agent.name,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: theme.textTheme.bodyMedium,
                  ),
                  Text(
                    [
                      agent.agentName,
                      agent.place,
                    ].where((part) => part.isNotEmpty).join(' · '),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: muted,
                  ),
                  Row(
                    children: [
                      if (quotaPause != null) ...[
                        const Icon(
                          Icons.schedule_outlined,
                          size: 12,
                          color: ManagementColors.waiting,
                        ),
                        const SizedBox(width: 4),
                      ] else if (tint != null) ...[
                        ManagementBusySign(
                          waits: tint == ManagementColors.waiting,
                        ),
                        const SizedBox(width: 4),
                      ],
                      Flexible(
                        child: Text(
                          [
                            quotaPause != null
                                ? state
                                : managementText(context, state),
                            if (note != null) managementText(context, note),
                            if (agent.botName case final name?)
                              managementText(context, 'Tells {name}', {
                                'name': name,
                              }),
                          ].join(' · '),
                          maxLines: problem == null ? 1 : 3,
                          overflow: TextOverflow.ellipsis,
                          style: muted?.copyWith(
                            color: agent.lost ? ManagementColors.waiting : tint,
                          ),
                        ),
                      ),
                    ],
                  ),
                ],
              ),
            ),
            if (action != null) ...[const SizedBox(width: 8), action],
          ],
        ),
      ),
    );
  }
}
