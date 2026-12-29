import 'package:flutter/material.dart';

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

/// A place in one line. A tooltip has all of it, and [more] below it.
class ManagementPlaceLine extends StatelessWidget {
  const ManagementPlaceLine({
    super.key,
    required this.text,
    this.icon,
    this.more,
    this.style,
  });
  final String text;
  final IconData? icon;
  final String? more;
  final TextStyle? style;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.colorScheme.onSurfaceVariant;
    return Tooltip(
      message: [text, ?more].join('\n'),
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
