import 'package:flutter/material.dart';

import 'management_localizations.dart';

/// The parts of a place, from the widest to the narrowest. [host] comes first
/// once chats reach worktrees of other computers.
String managementPlaceText({
  String? host,
  String? project,
  String? worktree,
  String? branch,
}) => [
  for (final part in [host, project, worktree, branch])
    if (part != null && part.trim().isNotEmpty) part.trim(),
].join(' › ');

/// A place in one line. A tooltip has all of it, between [title] and
/// [more].
class ManagementPlaceLine extends StatelessWidget {
  const ManagementPlaceLine({
    super.key,
    required this.text,
    this.icon,
    this.title,
    this.more,
    this.style,
  });
  final String text;
  final IconData? icon;
  final String? title;
  final String? more;
  final TextStyle? style;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.colorScheme.onSurfaceVariant;
    return Tooltip(
      message: [?title, text, ?more].join('\n'),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          if (icon case final icon?) ...[
            Icon(icon, size: 14, color: muted),
            const SizedBox(width: 4),
          ],
          Flexible(
            child: Text(
              text,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: style ?? theme.textTheme.bodySmall?.copyWith(color: muted),
            ),
          ),
        ],
      ),
    );
  }
}

/// The worktree that is open in the app, beside the title of a chat. The chat
/// itself is about every project, so this is no filter.
class ManagementOpenPlace extends StatelessWidget {
  const ManagementOpenPlace({
    super.key = const Key('management-open-place'),
    required this.project,
    required this.worktree,
    this.branch,
  });
  final String? project;
  final String worktree;
  final String? branch;

  @override
  Widget build(BuildContext context) {
    final branch = this.branch;
    return ManagementPlaceLine(
      icon: Icons.folder_open_outlined,
      text: managementPlaceText(project: project, worktree: worktree),
      title: managementText(context, 'Currently open'),
      more: branch == worktree ? null : branch,
    );
  }
}
