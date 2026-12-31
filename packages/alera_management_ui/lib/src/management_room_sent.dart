import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_colors.dart';
import 'management_localizations.dart';
import 'management_room_working.dart';

/// Whether [message] is what a Bot told an Agent. It matters to that Agent, so
/// the user sees one line of it at first.
bool managementRoomFolds(ManagementRoomMessage message) =>
    message.author == ManagementRoomAuthor.bot &&
    message.target != null &&
    message.event == null &&
    message.question == null;

/// Remembers in [opened] whether an entry shows in full, so it stays that way
/// while the list scrolls.
class ManagementRoomFold extends StatefulWidget {
  const ManagementRoomFold({
    super.key,
    required this.id,
    required this.opened,
    required this.builder,
  });
  final String id;
  final Set<String> opened;
  final Widget Function(bool open, VoidCallback toggle) builder;

  @override
  State<ManagementRoomFold> createState() => _ManagementRoomFoldState();
}

class _ManagementRoomFoldState extends State<ManagementRoomFold> {
  @override
  Widget build(BuildContext context) => widget.builder(
    widget.opened.contains(widget.id),
    () => setState(() {
      if (!widget.opened.remove(widget.id)) widget.opened.add(widget.id);
    }),
  );
}

/// Whether what a Bot told an Agent needs a look, because it may be lost.
Color? managementDeliveryTint(
  ColorScheme colors,
  ManagementRoomDelivery? state,
) => switch (state) {
  ManagementRoomDelivery.failed => colors.error,
  ManagementRoomDelivery.uncertain ||
  ManagementRoomDelivery.interrupted ||
  ManagementRoomDelivery.unknown => ManagementColors.waiting,
  _ => null,
};

/// One line for a message to an Agent: to whom, how it starts and what became
/// of it. A click shows the whole of it.
class ManagementRoomSentLine extends StatelessWidget {
  const ManagementRoomSentLine({
    super.key,
    required this.message,
    required this.when,
    required this.touch,
    required this.onOpen,
    this.state,
    this.busy,
    this.openAgent,
  });
  final ManagementRoomMessage message;
  final String when;
  final bool touch;
  final VoidCallback onOpen;
  final String? state;

  /// Shown instead of [state] while the Agent works on it.
  final ManagementBusyMark? busy;
  final Widget Function(bool labelled)? openAgent;

  /// Narrower than this, the words would push out what became of the message.
  static const labelledFrom = 560.0;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: colors.onSurfaceVariant,
    );
    final tint = managementDeliveryTint(colors, message.delivery);
    final start = message.text
        .split('\n')
        .map((line) => line.trim())
        .firstWhere((line) => line.isNotEmpty, orElse: () => '');
    return LayoutBuilder(
      builder: (context, whole) => Row(
        children: [
          Expanded(
            child: Tooltip(
              message: managementText(context, 'Show Message'),
              waitDuration: const Duration(milliseconds: 600),
              child: InkWell(
                key: ValueKey('management-sent-${message.id}'),
                onTap: onOpen,
                borderRadius: BorderRadius.circular(6),
                child: ConstrainedBox(
                  constraints: ManagementEntryKind.heading(touch),
                  child: LayoutBuilder(
                    builder: (context, size) => Row(
                      children: [
                        Icon(
                          Icons.subdirectory_arrow_right,
                          size: 14,
                          color: tint ?? colors.onSurfaceVariant,
                        ),
                        const SizedBox(width: 6),
                        Flexible(
                          flex: 2,
                          child: Text(
                            message.target!.name,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: theme.textTheme.labelMedium,
                          ),
                        ),
                        const SizedBox(width: 8),
                        Expanded(
                          flex: 3,
                          child: Text(
                            start,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: muted,
                          ),
                        ),
                        const SizedBox(width: 8),
                        if (busy case final busy?)
                          if (size.maxWidth < 480)
                            ManagementBusyMark(
                              waits: busy.waits,
                              since: busy.since,
                              brief: true,
                              touch: touch,
                            )
                          else
                            Flexible(flex: 2, child: busy)
                        else if (state case final state?) ...[
                          if (tint != null) ...[
                            Icon(Icons.error_outline, size: 12, color: tint),
                            const SizedBox(width: 4),
                          ],
                          Flexible(
                            flex: 2,
                            child: ManagementText(
                              state,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: muted?.copyWith(color: tint),
                            ),
                          ),
                        ],
                        // How long it runs says more where there is room for one.
                        if (busy == null || size.maxWidth >= 480) ...[
                          const SizedBox(width: 8),
                          Text(when, style: muted),
                        ],
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
          const SizedBox(width: 4),
          ?openAgent?.call(whole.maxWidth >= labelledFrom),
          managementFoldButton(context, open: false, touch: touch, tap: onOpen),
        ],
      ),
    );
  }
}

/// A button in the heading of an entry.
Widget managementEntryButton(
  BuildContext context, {
  required IconData icon,
  required String label,
  required bool touch,
  required VoidCallback onPressed,
}) => IconButton(
  tooltip: managementText(context, label),
  onPressed: onPressed,
  iconSize: 14,
  padding: EdgeInsets.zero,
  constraints: BoxConstraints.tight(
    touch ? const Size(34, 32) : const Size.square(24),
  ),
  style: IconButton.styleFrom(
    tapTargetSize: MaterialTapTargetSize.shrinkWrap,
    foregroundColor: Theme.of(context).colorScheme.onSurfaceVariant,
  ),
  icon: Icon(icon),
);

Widget managementFoldButton(
  BuildContext context, {
  required bool open,
  required bool touch,
  required VoidCallback tap,
}) => managementEntryButton(
  context,
  icon: open ? Icons.expand_less : Icons.expand_more,
  label: open ? 'Hide Message' : 'Show Message',
  touch: touch,
  onPressed: tap,
);
