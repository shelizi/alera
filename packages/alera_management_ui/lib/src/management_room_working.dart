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

  /// What it works on, or empty when nobody knows.
  String title,

  /// Shows an approval or a question instead of working.
  bool waits,

  /// Null when nobody knows.
  DateTime? since,

  /// Leads to its session.
  VoidCallback? open,
});

/// Everyone who works, above the composer, so a silent Agent does not look
/// like one that got nothing. One line until it is opened, however many there
/// are. Only the button of a row leaves the chat.
class ManagementRoomWorking extends StatefulWidget {
  const ManagementRoomWorking({
    super.key,
    required this.busy,
    this.touch = false,
  });
  final List<ManagementRoomBusy> busy;
  final bool touch;

  @override
  State<ManagementRoomWorking> createState() => _ManagementRoomWorkingState();
}

class _ManagementRoomWorkingState extends State<ManagementRoomWorking> {
  bool _open = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final small = theme.textTheme.bodySmall;
    final muted = theme.colorScheme.onSurfaceVariant;
    // Those who need the user come first.
    final busy = [
      ...widget.busy.where((one) => one.waits),
      ...widget.busy.where((one) => !one.waits),
    ];
    final waiting = busy.where((one) => one.waits).length;
    final working = busy.length - waiting;
    final only = busy.length == 1 ? busy.single : null;
    final words = [
      if (only != null)
        for (final word in [only.name, only.title])
          if (word.isNotEmpty) TextSpan(text: word),
      if (working > 0)
        TextSpan(
          text: only != null
              ? managementText(context, 'Working')
              : managementText(context, '{count} Working', {'count': working}),
          style: const TextStyle(color: ManagementColors.working),
        ),
      if (waiting > 0)
        TextSpan(
          text: only != null
              ? managementText(context, 'Waits for Your Answer')
              : managementText(context, '{count} Waiting for Your Answer', {
                  'count': waiting,
                }),
          style: const TextStyle(color: ManagementColors.waiting),
        ),
    ];
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 6),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          if (_open)
            ConstrainedBox(
              constraints: const BoxConstraints(maxHeight: 200),
              child: ListView(
                key: const Key('management-room-working-list'),
                shrinkWrap: true,
                padding: EdgeInsets.zero,
                children: [for (final one in busy) _row(context, one)],
              ),
            ),
          Semantics(
            button: true,
            expanded: _open,
            child: InkWell(
              key: const Key('management-room-working'),
              onTap: () => setState(() => _open = !_open),
              borderRadius: BorderRadius.circular(6),
              child: Padding(
                padding: EdgeInsets.symmetric(
                  horizontal: 6,
                  vertical: widget.touch ? 10 : 4,
                ),
                child: Row(
                  children: [
                    _BusySign(waits: working == 0),
                    const SizedBox(width: 6),
                    Flexible(
                      child: Text.rich(
                        TextSpan(
                          children: [
                            for (final (index, word) in words.indexed) ...[
                              if (index > 0) const TextSpan(text: ' · '),
                              word,
                            ],
                          ],
                        ),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: small?.copyWith(color: muted),
                      ),
                    ),
                    if (only?.since case final since?) ...[
                      const SizedBox(width: 6),
                      _Elapsed(since: since),
                    ],
                    Icon(
                      _open ? Icons.expand_more : Icons.expand_less,
                      size: 16,
                      color: muted,
                    ),
                  ],
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget _row(BuildContext context, ManagementRoomBusy one) {
    final theme = Theme.of(context);
    final small = theme.textTheme.bodySmall;
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 6),
      child: SizedBox(
        height: widget.touch ? 40 : 28,
        child: Row(
          children: [
            Tooltip(
              message: managementText(
                context,
                one.waits ? 'Waits for Your Answer' : 'Working',
              ),
              child: _BusySign(waits: one.waits),
            ),
            const SizedBox(width: 6),
            Expanded(
              child: Text.rich(
                TextSpan(
                  children: [
                    TextSpan(
                      text: one.name,
                      style: TextStyle(
                        color: one.waits
                            ? ManagementColors.waiting
                            : theme.colorScheme.onSurface,
                        fontWeight: FontWeight.w500,
                      ),
                    ),
                    if (one.title.isNotEmpty) TextSpan(text: ' · ${one.title}'),
                  ],
                ),
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: small?.copyWith(
                  color: theme.colorScheme.onSurfaceVariant,
                ),
              ),
            ),
            if (one.since case final since?) ...[
              const SizedBox(width: 8),
              _Elapsed(since: since),
            ],
            if (one.open case final open?)
              TextButton.icon(
                style: TextButton.styleFrom(
                  visualDensity: VisualDensity.compact,
                  padding: const EdgeInsets.symmetric(horizontal: 8),
                  minimumSize: Size(0, widget.touch ? 40 : 26),
                  tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                  textStyle: theme.textTheme.labelMedium,
                ),
                onPressed: open,
                iconAlignment: IconAlignment.end,
                icon: const Icon(Icons.arrow_outward, size: 12),
                label: const ManagementText('Open'),
              ),
          ],
        ),
      ),
    );
  }
}

class _BusySign extends StatelessWidget {
  const _BusySign({required this.waits});
  final bool waits;

  @override
  Widget build(BuildContext context) => SizedBox.square(
    dimension: 12,
    child: waits
        ? const Icon(
            Icons.notification_important_outlined,
            size: 12,
            color: ManagementColors.waiting,
          )
        : const Padding(
            padding: EdgeInsets.all(1),
            child: CircularProgressIndicator(
              strokeWidth: 1.5,
              color: ManagementColors.working,
            ),
          ),
  );
}

/// Counts on by itself, so nothing around it is drawn again.
class _Elapsed extends StatefulWidget {
  const _Elapsed({required this.since, this.color});
  final DateTime since;
  final Color? color;

  @override
  State<_Elapsed> createState() => _ElapsedState();
}

class _ElapsedState extends State<_Elapsed> {
  late final Timer _clock;

  @override
  void initState() {
    super.initState();
    _clock = Timer.periodic(const Duration(seconds: 1), (_) => setState(() {}));
  }

  @override
  void dispose() {
    _clock.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final elapsed = DateTime.now().difference(widget.since);
    return Text(
      // The clock of a phone may be behind that of the desktop.
      elapsed.isNegative ? '' : managementDuration(elapsed),
      style: theme.textTheme.bodySmall?.copyWith(
        color: widget.color ?? theme.colorScheme.onSurfaceVariant,
        fontFeatures: const [FontFeature.tabularFigures()],
      ),
    );
  }
}

/// What a Bot is saying right now, below the newest message.
class ManagementRoomLiveEntry extends StatelessWidget {
  const ManagementRoomLiveEntry({super.key, required this.reply});
  final ManagementRoomLiveReply reply;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.colorScheme.onSurfaceVariant;
    return Container(
      // The card of the answer it turns into.
      padding: ManagementEntryKind.padding,
      decoration: ManagementEntryKind.answer.decoration(theme.colorScheme),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          Row(
            children: [
              Icon(
                Icons.smart_toy_outlined,
                size: 14,
                color: ManagementColors.answer,
              ),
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
      ),
    );
  }
}

/// Turns while an Agent works, and says for how long.
class ManagementBusyMark extends StatelessWidget {
  const ManagementBusyMark({super.key, this.waits = false, this.since});
  final bool waits;
  final DateTime? since;

  @override
  Widget build(BuildContext context) {
    final color = waits ? ManagementColors.waiting : ManagementColors.working;
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 2),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          _BusySign(waits: waits),
          const SizedBox(width: 6),
          Flexible(
            child: ManagementText(
              waits ? 'Waits for Your Answer' : 'Working',
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: Theme.of(context).textTheme.bodySmall
                  ?.copyWith(color: color),
            ),
          ),
          if (since case final since? when !waits) ...[
            const SizedBox(width: 4),
            _Elapsed(since: since, color: color),
          ],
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
