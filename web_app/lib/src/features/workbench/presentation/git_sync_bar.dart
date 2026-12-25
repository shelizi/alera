import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/workspace_git_actions.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The branch and, when there is a remote, how far it is from it.
class const GitSyncBar({
  super.key,
  required final String runtimeId,
  required final String workspaceId,
  required final bool enabled,

  /// Shown while the state is unknown.
  required final String? branch,

  /// Null when the Host cannot manage branches.
  required final VoidCallback? onBranches,
  required final void Function(
    MobileGitSyncState state,
    MobileGitSyncAction action,
  )
  onSync,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final state = ref
        .watch(workspaceSyncStateProvider(runtimeId, workspaceId))
        .value;
    final target = state == null ? null : syncTarget(state);
    final current = state?.branch ?? branch ?? 'No Branch';
    final name = Align(
      alignment: .centerLeft,
      child: Tooltip(
        message: onBranches == null ? current : 'Branches ($current)',
        child: TextButton.icon(
          onPressed: enabled ? onBranches : null,
          icon: const Icon(LucideIcons.gitBranch, size: AleraTokens.space16),
          label: Text(current, overflow: .ellipsis),
        ),
      ),
    );
    if (state == null || target == null) return name;
    final published = state.upstream != null;
    final ahead = state.ahead ?? 0;
    final behind = state.behind ?? 0;
    final ready = enabled && state.canSyncBranch;
    Widget action(
      String tooltip,
      IconData icon,
      MobileGitSyncAction action, {
      required bool ready,
      String? label,
    }) {
      final onPressed = ready ? () => onSync(state, action) : null;
      final glyph = Icon(icon, size: AleraTokens.space16);
      return Tooltip(
        message: tooltip,
        child: label == null
            ? IconButton(
                visualDensity: .compact,
                onPressed: onPressed,
                icon: glyph,
              )
            : TextButton.icon(
                onPressed: onPressed,
                style: TextButton.styleFrom(
                  disabledForegroundColor: AleraTokens.foregroundFaint,
                  disabledIconColor: AleraTokens.foregroundFaint,
                ),
                icon: glyph,
                label: Text(label),
              ),
      );
    }

    return Row(
      children: [
        Expanded(child: name),
        action('Fetch', LucideIcons.cloudDownload, .fetch, ready: enabled),
        action(
          !published
              ? 'Publish the branch first'
              : state.clean
              ? 'Pull From ${target.label}'
              : 'Commit or discard changes before pulling',
          LucideIcons.arrowDown,
          .pull,
          label: '$behind',
          ready: ready && published && state.clean && behind > 0,
        ),
        action(
          published ? 'Push to ${target.label}' : 'Publish to ${target.label}',
          LucideIcons.arrowUp,
          .push,
          label: published ? '$ahead' : 'Publish',
          ready: ready && (!published || ahead > 0),
        ),
      ],
    );
  }
}
