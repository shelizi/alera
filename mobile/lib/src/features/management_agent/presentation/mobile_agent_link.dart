import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/management_agent/application/mobile_open_agents.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

const _icon = Icons.forum_outlined;

String? _label(ManagementRoomAgent? agent) => switch (agent) {
  final agent? when agent.followed => 'Remove from Chat',
  final agent? when agent.canJoin => 'Add to Chat',
  _ => null,
};

Future<void> _toggle(
  BuildContext context,
  ManagementRoomAgents agents,
  ManagementRoomAgent agent,
) async {
  // The menu it was chosen in is gone by then.
  final messenger = ScaffoldMessenger.of(context);
  String text(String source) => managementText(messenger.context, source);
  final done = agent.followed
      ? await agents.unfollow(agent)
      : await agents.follow(agent) != null;
  if (!messenger.mounted) return;
  messenger.showSnackBar(
    SnackBar(
      content: Text(
        text(
          !done
              ? agents.error ??
                    'The Agent could not be added. It may be closed.'
              : agent.followed
              ? 'The Agent no longer reports to the chat.'
              : 'The Agent reports to the chat from now on.',
        ),
      ),
    ),
  );
}

/// Adds an Agent to the group chat or takes it out, in the menu of its row.
/// Null when there is nothing to choose.
PopupMenuItem<T>? mobileAgentLinkItem<T>(
  BuildContext context,
  ManagementRoomAgents? agents,
  String tabId,
) {
  final agent = agents?.of(tabId);
  final label = _label(agent);
  return label == null
      ? null
      : PopupMenuItem<T>(
          onTap: () => unawaited(_toggle(context, agents!, agent!)),
          child: ManagementText(label),
        );
}

/// The same in the sheet with the actions of a tab.
class const MobileAgentLinkTile({
  super.key,
  required final String hostId,
  required final String tabId,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final agents = ref.watch(mobileOpenAgentsProvider(hostId)).value;
    if (agents == null) return const SizedBox.shrink();
    return ListenableBuilder(
      listenable: agents,
      builder: (context, _) {
        final agent = agents.of(tabId);
        final label = _label(agent);
        if (label == null) return const SizedBox.shrink();
        return ListTile(
          leading: const Icon(_icon),
          title: ManagementText(label),
          onTap: () {
            unawaited(_toggle(context, agents, agent!));
            Navigator.of(context).pop();
          },
        );
      },
    );
  }
}

/// Says above a Terminal that its Agent went on without the work it had. The
/// Terminal keeps its place in the tree, so it is not built anew.
class const MobileAgentLinkNotice({
  super.key,
  required final String hostId,
  required final String tabId,
  required final bool active,
  required final Widget child,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<MobileAgentLinkNotice> createState() =>
      _MobileAgentLinkNoticeState();
}

class _MobileAgentLinkNoticeState extends ConsumerState<MobileAgentLinkNotice> {
  /// Notices that were closed. The Agents can still be added from their menus.
  static final _closed = <(String, String)>{};

  @override
  Widget build(BuildContext context) {
    // A tab that is only kept warm asks for nothing.
    final agents = widget.active
        ? ref.watch(mobileOpenAgentsProvider(widget.hostId)).value
        : null;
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
                      _closed.contains((widget.hostId, widget.tabId))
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
    key: const Key('mobile-agent-link-notice'),
    color: AleraTokens.surfaceElevated,
    child: Padding(
      padding: const EdgeInsets.only(left: AleraTokens.space12),
      child: Row(
        children: [
          const Icon(
            _icon,
            size: AleraTokens.space16,
            color: AleraTokens.warning,
          ),
          const SizedBox(width: AleraTokens.space8),
          Expanded(
            child: ManagementText(
              'Does Not Report to the Chat',
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
              style: Theme.of(context).textTheme.bodySmall,
            ),
          ),
          TextButton(
            onPressed: agents.isChanging(agent.tabId)
                ? null
                : () => _toggle(context, agents, agent),
            child: const ManagementText('Add to Chat'),
          ),
          IconButton(
            tooltip: managementText(context, 'Close'),
            icon: const Icon(Icons.close),
            onPressed: () =>
                setState(() => _closed.add((widget.hostId, widget.tabId))),
          ),
        ],
      ),
    ),
  );
}
