import 'package:flutter/material.dart';

import 'management_colors.dart';
import 'management_localizations.dart';

/// The project a message is about, chosen with `#`.
class ManagementProjectTag extends StatelessWidget {
  const ManagementProjectTag({
    super.key,
    required this.name,
    this.onRemove,
    this.touch = false,
  });

  /// The whole name, on a target a finger can hit.
  final bool touch;
  final String name;

  /// Null where the message is about it anyway.
  final VoidCallback? onRemove;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final label = Padding(
      padding: EdgeInsets.symmetric(horizontal: 6, vertical: touch ? 14 : 4),
      child: Text(
        '# $name',
        key: const Key('management-project-tag'),
        maxLines: touch ? null : 1,
        overflow: touch ? null : TextOverflow.ellipsis,
        style: theme.textTheme.bodySmall?.copyWith(
          color: onRemove == null
              ? theme.colorScheme.onSurfaceVariant
              : ManagementColors.link,
        ),
      ),
    );
    if (onRemove == null) return label;
    return Tooltip(
      message: managementText(context, 'Remove Project from Message'),
      child: InkWell(
        onTap: onRemove,
        borderRadius: BorderRadius.circular(4),
        child: label,
      ),
    );
  }
}
