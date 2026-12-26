import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Connection, branch and running Agents along the bottom.
class const WorkbenchStatusBar({
  super.key,
  required final String runtimeId,
  required final String hostName,
  required final WorkspaceSummary? workspace,
  required final VoidCallback onSourceControl,
  required final VoidCallback onAgents,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final connection = ref.watch(hostConnectionProvider(runtimeId));
    final connected = connection.hasValue && !connection.hasError;
    final agents = ref.watch(hostCatalogProvider(runtimeId)).value?.agents;
    final style = Theme.of(context).textTheme.labelSmall
        ?.copyWith(color: AleraTokens.foregroundMuted);
    Widget item(IconData icon, String label, VoidCallback onTap, String hint) =>
        Tooltip(
          message: hint,
          child: InkWell(
            onTap: onTap,
            borderRadius: .circular(AleraTokens.radiusSm),
            child: Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: AleraTokens.space6,
                vertical: AleraTokens.space4,
              ),
              child: Row(
                mainAxisSize: .min,
                spacing: AleraTokens.space4,
                children: [
                  Icon(
                    icon,
                    size: AleraTokens.iconSm,
                    color: AleraTokens.foregroundMuted,
                  ),
                  Flexible(
                    child: Text(label, overflow: .ellipsis, style: style),
                  ),
                ],
              ),
            ),
          ),
        );
    return Container(
      height: AleraWebTokens.statusBarHeight,
      padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space12),
      decoration: const BoxDecoration(
        color: AleraTokens.surface,
        border: Border(top: BorderSide(color: AleraTokens.borderSubtle)),
      ),
      child: Row(
        spacing: AleraTokens.space8,
        children: [
          AleraStatusDot(active: connected),
          Flexible(
            child: Text(
              switch (connection) {
                AsyncValue(isLoading: true) => 'Connecting to $hostName',
                AsyncValue(hasError: true) => 'Disconnected from $hostName',
                _ => 'Connected to $hostName',
              },
              overflow: .ellipsis,
              style: style,
            ),
          ),
          if (workspace case final workspace?)
            Flexible(child: _branch(ref, workspace, item)),
          const Spacer(),
          if (agents != null && agents.isNotEmpty)
            for (final group in groupWorkspaceAgentRuns(agents))
              InkWell(
                onTap: onAgents,
                child: Tooltip(
                  message: '${group.runs.length} ${group.kind.name}',
                  child: Row(
                    spacing: AleraTokens.space4,
                    children: [
                      AgentRunStateIndicator(
                        status: group.runs.first,
                        size: AleraTokens.iconSm,
                      ),
                      Text('${group.runs.length}', style: style),
                    ],
                  ),
                ),
              ),
        ],
      ),
    );
  }

  Widget _branch(
    WidgetRef ref,
    WorkspaceSummary workspace,
    Widget Function(IconData, String, VoidCallback, String) item,
  ) {
    final sync = ref
        .watch(workspaceSyncStateProvider(runtimeId, workspace.id))
        .value;
    final changes = ref
        .watch(workspaceGitStatusProvider(runtimeId, workspace.id))
        .value
        ?.items
        .length;
    final branch = sync?.branch ?? workspace.branch;
    if (branch == null) return const SizedBox.shrink();
    return item(
      LucideIcons.gitBranch,
      [
        branch,
        if (sync?.behind case final behind? when behind > 0) '↓$behind',
        if (sync?.ahead case final ahead? when ahead > 0) '↑$ahead',
        if (changes != null && changes > 0) '+$changes',
      ].join('  '),
      onSourceControl,
      'Show Source Control',
    );
  }
}
