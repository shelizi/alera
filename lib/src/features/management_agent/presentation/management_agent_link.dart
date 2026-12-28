import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera/src/features/management_agent/application/management_open_agents.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

const managementAgentLinkIcon = Icons.forum_outlined;

/// What a menu offers for the Agent of a tab, or null when there is nothing
/// to add or take out.
String? managementAgentLinkLabel(
  BuildContext context,
  ManagementRoomAgent? agent,
) => switch (agent) {
  final agent? when agent.followed => managementText(
    context,
    'Remove from Chat',
  ),
  final agent? when agent.canJoin => managementText(context, 'Add to Chat'),
  _ => null,
};

/// Adds the Agent to the group chat, or takes it out.
Future<void> toggleManagementAgentLink(
  BuildContext context,
  ManagementRoomAgents agents,
  ManagementRoomAgent agent,
) async {
  final done = agent.followed
      ? await agents.unfollow(agent)
      : await agents.follow(agent) != null;
  if (!context.mounted) return;
  AleraToast.show(
    context,
    message: managementText(
      context,
      !done
          ? agents.error ?? 'The Agent could not be added. It may be closed.'
          : agent.followed
          ? 'The Agent no longer reports to the chat.'
          : 'The Agent reports to the chat from now on.',
    ),
    tone: done ? .success : .error,
  );
}

/// Says above a Terminal that its Agent went on without the work it had. The
/// Terminal keeps its place in the tree, so it is not built anew.
class const ManagementAgentLinkNotice({
  super.key,
  required final String tabId,
  required final Widget child,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<ManagementAgentLinkNotice> createState() =>
      _ManagementAgentLinkNoticeState();
}

class _ManagementAgentLinkNoticeState
    extends ConsumerState<ManagementAgentLinkNotice> {
  /// Tabs whose notice was closed. They can still be added from their menus.
  static final _closed = <String>{};

  @override
  Widget build(BuildContext context) {
    final agents = ref.watch(managementOpenAgentsProvider);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (agents != null)
          ListenableBuilder(
            listenable: agents,
            builder: (context, _) {
              final agent = agents.of(widget.tabId);
              return agent == null ||
                      !agent.lost ||
                      !agent.canJoin ||
                      _closed.contains(widget.tabId)
                  ? const SizedBox.shrink()
                  : _notice(context, agents, agent);
            },
          ),
        Expanded(child: widget.child),
      ],
    );
  }

  Widget _notice(
    BuildContext context,
    ManagementRoomAgents agents,
    ManagementRoomAgent agent,
  ) => Material(
    key: const Key('management-agent-link-notice'),
    color: AleraTokens.surfaceElevated,
    child: Padding(
      padding: const EdgeInsets.only(left: AleraTokens.space12),
      child: Row(
        children: [
          const Icon(
            managementAgentLinkIcon,
            size: AleraTokens.iconMd,
            color: AleraTokens.warning,
          ),
          const SizedBox(width: AleraTokens.space8),
          Expanded(
            child: Text(
              managementText(context, 'Does Not Report to the Chat'),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: Theme.of(context).textTheme.bodySmall,
            ),
          ),
          TextButton(
            onPressed: agents.isChanging(agent.tabId)
                ? null
                : () => toggleManagementAgentLink(context, agents, agent),
            child: Text(managementText(context, 'Add to Chat')),
          ),
          AleraIconButton(
            tooltip: 'Close',
            icon: Icons.close,
            onPressed: () => setState(() => _closed.add(widget.tabId)),
          ),
        ],
      ),
    ),
  );
}
