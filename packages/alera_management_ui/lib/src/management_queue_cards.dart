import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_localizations.dart';
import 'management_transcript_line.dart';

/// What waits above the composer, as one frame that the composer closes.
class ManagementTray extends StatelessWidget {
  const ManagementTray({super.key, required this.sections});
  final List<Widget> sections;

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    final side = BorderSide(color: colors.outlineVariant);
    return Container(
      margin: const EdgeInsets.symmetric(horizontal: 8),
      clipBehavior: Clip.antiAlias,
      foregroundDecoration: _TrayFrame(side.color),
      decoration: BoxDecoration(
        color: colors.surfaceContainerHighest,
        borderRadius: const BorderRadius.vertical(top: Radius.circular(14)),
      ),
      child: Material(
        type: MaterialType.transparency,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            for (final (index, section) in sections.indexed) ...[
              if (index > 0) Divider(height: 1, color: side.color),
              section,
            ],
          ],
        ),
      ),
    );
  }
}

/// What the Agent has and did not read yet. It cannot be taken back.
class ManagementUnreadMessages extends StatelessWidget {
  const ManagementUnreadMessages({super.key, required this.texts});
  final List<String> texts;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    return Padding(
      padding: const EdgeInsets.fromLTRB(10, 6, 10, 6),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          ManagementText('Given to the Agent, Not Read Yet', style: muted),
          for (final text in texts)
            Text(
              text.trim(),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.bodySmall,
            ),
        ],
      ),
    );
  }
}

/// A line around the top and the sides only.
class _TrayFrame extends Decoration {
  const _TrayFrame(this.color);
  final Color color;

  @override
  BoxPainter createBoxPainter([VoidCallback? onChanged]) =>
      _TrayFramePainter(color);
}

class _TrayFramePainter extends BoxPainter {
  _TrayFramePainter(this.color);
  final Color color;

  @override
  void paint(Canvas canvas, Offset offset, ImageConfiguration configuration) {
    final box = (offset & configuration.size!).deflate(0.5);
    const radius = Radius.circular(13.5);
    canvas.drawPath(
      Path()
        ..moveTo(box.left, box.bottom + 0.5)
        ..lineTo(box.left, box.top + radius.y)
        ..arcToPoint(box.topLeft + Offset(radius.x, 0), radius: radius)
        ..lineTo(box.right - radius.x, box.top)
        ..arcToPoint(box.topRight + Offset(0, radius.y), radius: radius)
        ..lineTo(box.right, box.bottom + 0.5),
      Paint()
        ..color = color
        ..style = PaintingStyle.stroke,
    );
  }
}

/// Follow-ups that wait for the running turn.
class ManagementQueueCards extends StatelessWidget {
  const ManagementQueueCards({
    super.key,
    required this.queue,
    required this.touch,
    required this.open,
    required this.onToggle,
    required this.onEdit,
    required this.onDelete,
    required this.onClear,
    required this.onResume,
    required this.onSendNow,
  });
  final ManagementPromptQueue queue;
  final bool touch;
  final bool open;
  final VoidCallback onToggle;

  /// Null while the composer already holds something.
  final ValueChanged<int>? onEdit;
  final ValueChanged<int> onDelete;
  final VoidCallback onClear;
  final VoidCallback? onResume;

  /// Interrupts the running turn, then sends this message first.
  final ValueChanged<int>? onSendNow;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final small = TextButton.styleFrom(
      minimumSize: Size(0, touch ? 36 : 24),
      padding: const EdgeInsets.symmetric(horizontal: 8),
      tapTargetSize: MaterialTapTargetSize.shrinkWrap,
      textStyle: theme.textTheme.bodySmall,
    );
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        InkWell(
          onTap: onToggle,
          child: Container(
            constraints: BoxConstraints(minHeight: touch ? 40 : 32),
            padding: const EdgeInsets.only(left: 10, right: 8),
            child: Row(
              children: [
                Flexible(
                  child: ManagementText(
                    open ? 'Queued' : '{count} queued',
                    values: open ? const {} : {'count': queue.items.length},
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: theme.textTheme.bodySmall?.copyWith(
                      color: colors.onSurface,
                      fontWeight: FontWeight.w500,
                    ),
                  ),
                ),
                const SizedBox(width: 4),
                Icon(
                  open ? Icons.expand_more : Icons.chevron_right,
                  size: 14,
                  color: colors.onSurfaceVariant,
                ),
                const Spacer(),
                if (queue.paused) ...[
                  TextButton(
                    style: small,
                    onPressed: onClear,
                    child: const ManagementText('Clear All'),
                  ),
                  const SizedBox(width: 4),
                  FilledButton(
                    style: small,
                    onPressed: onResume,
                    child: const ManagementText('Resume'),
                  ),
                ],
              ],
            ),
          ),
        ),
        if (queue.paused)
          Padding(
            padding: const EdgeInsets.fromLTRB(10, 0, 10, 6),
            child: ManagementText(
              'Queued messages are paused because the last turn did not finish normally.',
              style: theme.textTheme.bodySmall?.copyWith(
                color: colors.onSurfaceVariant,
              ),
            ),
          ),
        if (open)
          ConstrainedBox(
            constraints: const BoxConstraints(maxHeight: 160),
            child: ListView.builder(
              shrinkWrap: true,
              primary: false,
              padding: const EdgeInsets.only(bottom: 4),
              itemCount: queue.items.length,
              itemBuilder: (context, index) => _QueuedRow(
                key: ValueKey('management-queued-$index'),
                message: queue.items[index],
                touch: touch,
                onSendNow: onSendNow == null ? null : () => onSendNow!(index),
                onEdit: onEdit == null ? null : () => onEdit!(index),
                onDelete: () => onDelete(index),
              ),
            ),
          ),
      ],
    );
  }
}

class _QueuedRow extends StatefulWidget {
  const _QueuedRow({
    super.key,
    required this.message,
    required this.touch,
    required this.onSendNow,
    required this.onEdit,
    required this.onDelete,
  });
  final ManagementDraftMessage message;
  final bool touch;
  final VoidCallback? onSendNow;
  final VoidCallback? onEdit;
  final VoidCallback onDelete;

  @override
  State<_QueuedRow> createState() => _QueuedRowState();
}

class _QueuedRowState extends State<_QueuedRow> {
  bool _hovered = false;
  bool _focused = false;

  @override
  Widget build(BuildContext context) {
    final muted = Theme.of(context).colorScheme.onSurfaceVariant;
    final message = widget.message;
    Widget button(String tooltip, IconData icon, VoidCallback? onPressed) =>
        IconButton(
          tooltip: managementText(context, tooltip),
          onPressed: onPressed,
          iconSize: 14,
          padding: EdgeInsets.zero,
          constraints: BoxConstraints.tightFor(
            width: widget.touch ? 40 : 24,
            height: widget.touch ? 40 : 24,
          ),
          style: IconButton.styleFrom(
            tapTargetSize: MaterialTapTargetSize.shrinkWrap,
            foregroundColor: muted,
          ),
          icon: Icon(icon),
        );
    return MouseRegion(
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: Focus(
        canRequestFocus: false,
        onFocusChange: (focused) => setState(() => _focused = focused),
        child: Padding(
          padding: const EdgeInsets.fromLTRB(10, 2, 8, 2),
          child: Row(
            children: [
              Icon(Icons.playlist_add, size: 14, color: muted),
              const SizedBox(width: 6),
              Expanded(
                child: Text(
                  [
                    if (message.project case final about?) '# ${about.name}',
                    if (managementWordsOnly(message.text).trim().isNotEmpty)
                      managementWordsOnly(message.text)
                          .trim()
                          .replaceAll(RegExp(r'\s+'), ' '),
                    if (message.attachments.isNotEmpty)
                      '📎 ${message.attachments.map((item) => item.name).join(', ')}',
                  ].join(' '),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: managementBody(context),
                ),
              ),
              Opacity(
                opacity: widget.touch || _hovered || _focused ? 1 : 0,
                child: Row(
                  children: [
                    button(
                      'Edit Queued Message',
                      Icons.edit_outlined,
                      widget.onEdit,
                    ),
                    button(
                      'Delete Queued Message',
                      Icons.delete_outline,
                      widget.onDelete,
                    ),
                  ],
                ),
              ),
              button(
                'Send Now, Stopping the Current Turn',
                Icons.subdirectory_arrow_right,
                widget.onSendNow,
              ),
            ],
          ),
        ),
      ),
    );
  }
}
