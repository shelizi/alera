import 'package:flutter/material.dart';

import 'management_localizations.dart';

/// Above the first message nobody had seen.
class ManagementUnreadLine extends StatelessWidget {
  const ManagementUnreadLine({super.key});

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final color = theme.colorScheme.primary;
    final line = Expanded(
      child: Divider(height: 1, color: color.withValues(alpha: 0.4)),
    );
    return Padding(
      padding: const EdgeInsets.only(bottom: 12),
      child: Row(
        spacing: 8,
        children: [
          line,
          ManagementText(
            'Unread Messages',
            style: theme.textTheme.labelSmall?.copyWith(color: color),
          ),
          line,
        ],
      ),
    );
  }
}
