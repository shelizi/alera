import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_localizations.dart';

/// Follow-ups that wait for the running turn, directly above the composer.
class ManagementQueueCards extends StatelessWidget {
  const ManagementQueueCards({
    super.key,
    required this.queue,
    required this.onEdit,
    required this.onDelete,
    required this.onResume,
    required this.onSendNow,
  });
  final ManagementPromptQueue queue;

  /// Null while the composer already holds something.
  final ValueChanged<int>? onEdit;
  final ValueChanged<int> onDelete;
  final VoidCallback? onResume;

  /// Interrupts the running turn, then sends this message first.
  final ValueChanged<int>? onSendNow;

  static String _label(ManagementDraftMessage message) => [
    if (message.text.trim().isNotEmpty) message.text,
    if (message.attachments.isNotEmpty)
      '📎 ${message.attachments.map((item) => item.name).join(', ')}',
  ].join('\n');

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final muted = theme.textTheme.labelSmall?.copyWith(
      color: colors.onSurfaceVariant,
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(
              child: ManagementText(
                queue.paused
                    ? 'Queued messages are paused because the last turn did not finish normally.'
                    : '{count} queued, sent when this turn ends',
                values: queue.paused ? const {} : {'count': queue.items.length},
                style: muted,
              ),
            ),
            if (queue.paused)
              TextButton(
                onPressed: onResume,
                child: const ManagementText('Resume'),
              ),
          ],
        ),
        ConstrainedBox(
          constraints: const BoxConstraints(maxHeight: 140),
          child: ListView.builder(
            shrinkWrap: true,
            primary: false,
            itemCount: queue.items.length,
            itemBuilder: (context, index) => Container(
              key: ValueKey('management-queued-$index'),
              margin: const EdgeInsets.only(bottom: 4),
              padding: const EdgeInsets.only(left: 12),
              decoration: BoxDecoration(
                color: colors.surfaceContainerLow,
                borderRadius: BorderRadius.circular(10),
                border: Border.all(color: colors.outlineVariant),
              ),
              child: Row(
                children: [
                  Expanded(
                    child: Text(
                      _label(queue.items[index]),
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                      style: theme.textTheme.bodyMedium,
                    ),
                  ),
                  IconButton(
                    tooltip: managementText(
                      context,
                      'Send Now, Stopping the Current Turn',
                    ),
                    onPressed: onSendNow == null
                        ? null
                        : () => onSendNow!(index),
                    icon: const Icon(Icons.arrow_upward, size: 16),
                  ),
                  IconButton(
                    tooltip: managementText(context, 'Edit Queued Message'),
                    onPressed: onEdit == null ? null : () => onEdit!(index),
                    icon: const Icon(Icons.edit_outlined, size: 16),
                  ),
                  IconButton(
                    tooltip: managementText(context, 'Delete Queued Message'),
                    onPressed: () => onDelete(index),
                    icon: const Icon(Icons.close, size: 16),
                  ),
                ],
              ),
            ),
          ),
        ),
      ],
    );
  }
}
