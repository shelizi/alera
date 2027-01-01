import 'package:flutter/material.dart';

import 'management_localizations.dart';

/// The head of a work card with little room: the title of the work first, then
/// its project and branch in one line.
class ManagementWorkHeading extends StatelessWidget {
  const ManagementWorkHeading({
    super.key,
    required this.messageId,
    required this.title,
    required this.branch,
    required this.width,
    required this.touch,
    this.project,
    this.onProject,
    this.host,
    this.expanded,
    this.onTap,
    this.openOn,
  });
  final String messageId;
  final String title;
  final String branch;
  final String? project;
  final VoidCallback? onProject;

  /// The other computer it has to do with.
  final Widget? host;

  /// The most the card can give a line.
  final double width;
  final bool touch;

  /// Whether the hidden quote shows. Null where there is none, and the title
  /// leads to the Terminal instead.
  final bool? expanded;
  final VoidCallback? onTap;

  /// The other computer its Terminal is on.
  final String? openOn;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: colors.onSurfaceVariant,
    );
    // Only the branch gives way, as it is the longest and says the least.
    final place = Row(
      children: [
        if (host case final host?) ...[
          ConstrainedBox(
            constraints: BoxConstraints(maxWidth: width * 0.3),
            child: host,
          ),
          const SizedBox(width: 8),
        ],
        if (project case final project?) ...[
          ConstrainedBox(
            constraints: BoxConstraints(maxWidth: width * 0.5),
            child: InkWell(
              onTap: onProject,
              borderRadius: BorderRadius.circular(4),
              child: Text(
                '# $project',
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: muted,
              ),
            ),
          ),
          const SizedBox(width: 8),
        ],
        Flexible(
          child: Text(
            branch,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: muted,
          ),
        ),
      ],
    );
    final words = ConstrainedBox(
      constraints: BoxConstraints(minHeight: touch ? 32 : 0),
      child: Row(
        children: [
          Expanded(
            child: Text(
              title,
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.bodyMedium?.copyWith(
                color: colors.onSurface,
                fontWeight: FontWeight.w600,
              ),
            ),
          ),
          if (expanded case final expanded?)
            Icon(
              expanded ? Icons.expand_less : Icons.expand_more,
              size: 16,
              color: colors.onSurfaceVariant,
            ),
        ],
      ),
    );
    return Padding(
      padding: const EdgeInsets.only(left: 20, top: 2),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          if (title.isNotEmpty)
            if (onTap == null)
              words
            else
              Tooltip(
                message: switch ((expanded, openOn)) {
                  (true, _) => managementText(context, 'Hide Message'),
                  (false, _) => managementText(context, 'Show Message'),
                  (null, final name?) => managementText(
                    context,
                    'Open On {name}',
                    {'name': name},
                  ),
                  _ => managementText(context, 'Open Agent'),
                },
                child: InkWell(
                  key: ValueKey('management-work-title-$messageId'),
                  onTap: onTap,
                  borderRadius: BorderRadius.circular(4),
                  child: words,
                ),
              ),
          place,
        ],
      ),
    );
  }
}
