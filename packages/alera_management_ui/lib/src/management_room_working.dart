import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_colors.dart';
import 'management_localizations.dart';
import 'management_markdown.dart';
import 'management_transcript_line.dart';

/// Someone who has a message or a task right now.
typedef ManagementRoomBusy = ({
  String name,

  /// Shows an approval or a question instead of working.
  bool waits,

  /// Null when nobody knows.
  DateTime? since,
  VoidCallback? open,
});

/// Everyone who works, above the composer, so a silent Agent does not look
/// like one that got nothing.
class ManagementRoomWorking extends StatelessWidget {
  const ManagementRoomWorking({super.key, required this.busy});
  final List<ManagementRoomBusy> busy;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 2),
    child: Wrap(
      spacing: 12,
      runSpacing: 2,
      children: [
        for (final one in busy)
          InkWell(
            onTap: one.open,
            borderRadius: BorderRadius.circular(4),
            child: ManagementBusyMark(
              name: one.name,
              waits: one.waits,
              since: one.since,
            ),
          ),
      ],
    ),
  );
}

/// What a Bot is saying right now, below the newest message.
class ManagementRoomLiveEntry extends StatelessWidget {
  const ManagementRoomLiveEntry({super.key, required this.reply});
  final ManagementRoomLiveReply reply;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.colorScheme.onSurfaceVariant;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        Row(
          children: [
            Icon(Icons.smart_toy_outlined, size: 14, color: muted),
            const SizedBox(width: 6),
            Flexible(
              child: Text(
                reply.name,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: theme.textTheme.labelLarge,
              ),
            ),
            const SizedBox(width: 8),
            const ManagementBusyMark(),
          ],
        ),
        if (reply.text.trim().isNotEmpty)
          Padding(
            padding: const EdgeInsets.only(left: 20, top: 2),
            child: ManagementMarkdown(source: reply.text),
          ),
        if (reply.tool case final tool? when tool.trim().isNotEmpty)
          Padding(
            padding: const EdgeInsets.only(left: 20, top: 2),
            child: Text(
              tool.trim(),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.bodySmall?.copyWith(color: muted),
            ),
          ),
      ],
    );
  }
}

/// Turns while an Agent works, and says for how long.
class ManagementBusyMark extends StatefulWidget {
  const ManagementBusyMark({
    super.key,
    this.name,
    this.waits = false,
    this.since,
  });

  /// Left out beside a message, which already names the Agent.
  final String? name;
  final bool waits;
  final DateTime? since;

  @override
  State<ManagementBusyMark> createState() => _ManagementBusyMarkState();
}

class _ManagementBusyMarkState extends State<ManagementBusyMark> {
  Timer? _clock;

  void _watch() {
    final runs = widget.since != null && !widget.waits;
    if (runs == (_clock != null)) return;
    _clock?.cancel();
    _clock = runs
        ? Timer.periodic(const Duration(seconds: 1), (_) => setState(() {}))
        : null;
  }

  @override
  void initState() {
    super.initState();
    _watch();
  }

  @override
  void didUpdateWidget(ManagementBusyMark old) {
    super.didUpdateWidget(old);
    _watch();
  }

  @override
  void dispose() {
    _clock?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final color = widget.waits
        ? ManagementColors.waiting
        : ManagementColors.working;
    final since = widget.since;
    final elapsed = since == null ? null : DateTime.now().difference(since);
    // The clock of a phone may be behind that of the desktop.
    final time = widget.waits || elapsed == null || elapsed.isNegative
        ? ''
        : managementDuration(elapsed);
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 2),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          if (widget.waits)
            Icon(Icons.notification_important_outlined, size: 12, color: color)
          else
            SizedBox.square(
              dimension: 10,
              child: CircularProgressIndicator(strokeWidth: 1.5, color: color),
            ),
          const SizedBox(width: 6),
          Flexible(
            child: Text(
              [
                [
                  ?widget.name,
                  managementText(
                    context,
                    widget.waits ? 'Waits for Your Answer' : 'Working',
                  ),
                ].join(' · '),
                time,
              ].where((part) => part.isNotEmpty).join(' '),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.bodySmall?.copyWith(
                color: color,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
          ),
        ],
      ),
    );
  }
}

/// The messages that a worker has right now: the last one it was given before
/// it reports.
Set<String> managementRoomOpenMessages(List<ManagementRoomMessage> messages) =>
    {
      for (final message in messages)
        if (message.target case final target?
            when !target.bot &&
                message.delivery == ManagementRoomDelivery.delivered)
          target.id: message.id,
    }.values.toSet();
