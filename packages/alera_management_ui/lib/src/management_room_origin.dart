import 'package:flutter/material.dart';

import 'management_colors.dart';
import 'management_localizations.dart';
import 'management_web_links.dart';

/// Where a message of a Bot chat came from: the group chat, or its lead.
class const ManagementRoomOrigin({
  required final String? lead,

  /// Everything the Agent got, with what Alera wrote around the words.
  required final String sent,
  required final bool open,
  required final ValueChanged<bool> onOpen,
});

/// A small line above the words. It opens to everything that was sent.
class const ManagementRoomOriginTag(
  final ManagementRoomOrigin origin, {
  required final bool touch,
  super.key,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.colorScheme.onSurfaceVariant;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.end,
      children: [
        Semantics(
          expanded: origin.open,
          child: TextButton.icon(
            key: const ValueKey('management-room-origin'),
            onPressed: () => origin.onOpen(!origin.open),
            style: TextButton.styleFrom(
              minimumSize: Size(0, touch ? 40 : 24),
              padding: const EdgeInsets.symmetric(horizontal: 6),
              tapTargetSize: MaterialTapTargetSize.shrinkWrap,
              foregroundColor: ManagementColors.link,
              textStyle: theme.textTheme.bodySmall,
            ),
            iconAlignment: IconAlignment.end,
            icon: Icon(
              origin.open ? Icons.expand_less : Icons.expand_more,
              size: 14,
            ),
            label: ManagementText(
              origin.lead == null ? 'Group Chat' : 'From {name}',
              values: {'name': ?origin.lead},
            ),
          ),
        ),
        if (origin.open)
          Container(
            constraints: const BoxConstraints(maxHeight: 240),
            padding: const EdgeInsets.only(bottom: 6),
            child: SingleChildScrollView(
              child: ManagementSelectableWords(
                origin.sent,
                style: theme.textTheme.bodySmall?.copyWith(color: muted),
              ),
            ),
          ),
      ],
    );
  }
}
