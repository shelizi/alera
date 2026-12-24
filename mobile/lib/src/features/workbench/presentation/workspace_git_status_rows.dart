import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:flutter/material.dart';

typedef GitRepositoryAction = ({
  IconData icon,
  String label,
  VoidCallback onSelected,
});

/// The branch and every repository-level action in a single row, so the changed
/// files start near the top of a narrow side panel.
class GitRepositoryBar extends StatelessWidget {
  const GitRepositoryBar({
    super.key,
    required this.branch,
    required this.busy,
    required this.onSwitch,
    required this.onSync,
    required this.actions,
  });

  final String? branch;
  final bool busy;

  /// Null when the Host cannot switch this workspace's branch.
  final VoidCallback? onSwitch;

  /// Null when the Host does not support remote sync.
  final VoidCallback? onSync;
  final List<GitRepositoryAction> actions;

  @override
  Widget build(BuildContext context) {
    final name = branch;
    final label = Row(
      children: [
        const Icon(
          Icons.account_tree_outlined,
          color: AleraTokens.foregroundMuted,
        ),
        const SizedBox(width: AleraTokens.space12),
        if (name != null)
          Flexible(
            child: Text(
              name,
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
              semanticsLabel: '${mobileText(context, 'Current branch')}: $name',
              style: Theme.of(context).textTheme.titleSmall,
            ),
          ),
        if (name != null && onSwitch != null)
          const Icon(Icons.arrow_drop_down, color: AleraTokens.foregroundMuted),
      ],
    );
    final branchArea = ConstrainedBox(
      constraints: const BoxConstraints(minHeight: AleraTokens.minTapTarget),
      child: Padding(
        padding: const EdgeInsets.only(left: AleraTokens.space16),
        child: label,
      ),
    );
    return Padding(
      padding: const EdgeInsets.only(right: AleraTokens.space4),
      child: Row(
        children: [
          Expanded(
            child: name == null || onSwitch == null
                ? branchArea
                : Tooltip(
                    message: mobileText(context, 'Switch'),
                    child: Semantics(
                      button: true,
                      child: InkWell(
                        onTap: busy ? null : onSwitch,
                        child: branchArea,
                      ),
                    ),
                  ),
          ),
          if (onSync != null)
            IconButton(
              tooltip: mobileText(context, 'Remote Sync'),
              onPressed: busy ? null : onSync,
              icon: const Icon(Icons.sync),
            ),
          if (actions.isNotEmpty)
            PopupMenuButton<GitRepositoryAction>(
              tooltip: mobileText(context, 'More Git Actions'),
              iconColor: AleraTokens.foregroundMuted,
              enabled: !busy,
              onSelected: (action) => action.onSelected(),
              itemBuilder: (context) => [
                for (final action in actions)
                  PopupMenuItem(
                    value: action,
                    child: Row(
                      children: [
                        Icon(action.icon, color: AleraTokens.foregroundMuted),
                        const SizedBox(width: AleraTokens.space12),
                        Flexible(child: MobileText(action.label)),
                      ],
                    ),
                  ),
              ],
            ),
        ],
      ),
    );
  }
}

/// A changed file with its name first and its folder on the second line. The
/// surrounding group already says whether the change is staged.
class GitChangedFileTile extends StatelessWidget {
  const GitChangedFileTile({
    super.key,
    required this.item,
    required this.actions,
    required this.onTap,
    required this.onLongPress,
  });

  final MobileWorkspaceGitStatusEntry item;
  final List<Widget> actions;
  final VoidCallback? onTap;
  final VoidCallback? onLongPress;

  @override
  Widget build(BuildContext context) {
    final (:folder, :name) = splitGitChangePath(item.relativePath);
    final status = mobileText(
      context,
      item.untracked ? 'Untracked' : gitChangeStatusLabel(item.status),
    );
    return ListTile(
      visualDensity: VisualDensity.compact,
      minVerticalPadding: AleraTokens.space4,
      horizontalTitleGap: AleraTokens.space12,
      contentPadding: const EdgeInsets.only(
        left: AleraTokens.space16,
        right: AleraTokens.space4,
      ),
      leading: Icon(_statusIcon(item.status)),
      title: Text(name, maxLines: 2, overflow: TextOverflow.ellipsis),
      subtitle: Text(
        folder.isEmpty ? status : '$status · $folder',
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: Theme.of(context).textTheme.bodySmall
            ?.copyWith(color: AleraTokens.foregroundMuted),
      ),
      trailing: actions.isEmpty
          ? null
          : Row(mainAxisSize: MainAxisSize.min, children: actions),
      onTap: onTap,
      onLongPress: onLongPress,
    );
  }
}

/// Git reports `/` separators on every Host, and an untracked folder keeps its
/// trailing slash, which stays with the name so it still reads as a folder.
({String folder, String name}) splitGitChangePath(String path) {
  final end = path.endsWith('/') ? path.length - 1 : path.length;
  final slash = end <= 0 ? -1 : path.lastIndexOf('/', end - 1);
  return slash < 0
      ? (folder: '', name: path)
      : (folder: path.substring(0, slash), name: path.substring(slash + 1));
}

IconData _statusIcon(String status) => switch (status) {
  'added' => Icons.add_circle_outline,
  'deleted' => Icons.remove_circle_outline,
  'conflict' => Icons.warning_amber_outlined,
  'renamed' => Icons.drive_file_rename_outline,
  _ => Icons.edit_note,
};

String gitChangeStatusLabel(String status) => switch (status) {
  'added' => 'Added or untracked',
  'deleted' => 'Deleted',
  'conflict' => 'Merge conflict',
  'renamed' => 'Renamed',
  _ => 'Modified',
};
