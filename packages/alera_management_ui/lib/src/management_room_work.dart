import 'package:alera_management/alera_management.dart';
import 'package:alera_shared/agent_preview_text.dart';
import 'package:flutter/material.dart';

import 'management_agent_renewal.dart';
import 'management_assignment_card.dart';
import 'management_cache_time.dart';
import 'management_colors.dart';
import 'management_link_scope.dart';
import 'management_localizations.dart';
import 'management_remote_work_widgets.dart';
import 'management_room_working.dart';
import 'management_transcript_line.dart';

/// What a person can do with some work. Anything left out is hidden.
typedef ManagementRoomWorkActions = ({
  /// Ends the answer a Bot is writing.
  VoidCallback? stop,

  /// Ends an Agent and its tab.
  VoidCallback? close,
  VoidCallback? reopen,

  /// Asks the computer it runs on how it stands.
  VoidCallback? check,

  /// Leads to its session.
  VoidCallback? open,
});

/// What someone works on, for the working list and the board.
class ManagementRoomWork {
  /// The answer a Bot is writing. [title] is what it was asked.
  const ManagementRoomWork.bot({
    required this.name,
    required this.title,
    required this.actions,
    this.asks,
    this.cache,
  }) : place = '',
       item = null,
       onOpenHandover = null;

  ManagementRoomWork.worker(
    ManagementAssignment this.item,
    this.actions, {
    required this.place,
    this.onOpenHandover,
  }) : name = item.profileName,
       title = item.title,
       asks = item.approval?.title,
       cache = item.cache;

  final String name;
  final String title;

  /// The project and the worktree.
  final String place;

  /// What it asks to be allowed.
  final String? asks;
  final ManagementCache? cache;
  final ManagementAssignment? item;
  final ManagementRoomWorkActions actions;
  final VoidCallback? onOpenHandover;

  /// Handed over after a long quota pause.
  bool get handedOver => item?.handedOverTo != null;

  /// Paused due to quota or rate limit and waiting to resume.
  bool get quotaPaused => !handedOver && item?.quotaPause != null;

  /// Shows an approval or a question instead of working.
  bool get waits =>
      !handedOver &&
      !quotaPaused &&
      (item?.activity == ManagementWorkerActivity.waiting ||
          asks != null ||
          item?.state == ManagementAssignmentState.needsInput &&
              item?.activity != ManagementWorkerActivity.working);
  bool get works =>
      !handedOver &&
      !quotaPaused &&
      !waits &&
      (item == null || item!.activity == ManagementWorkerActivity.working);

  /// Null when nobody knows.
  DateTime? get since => works || waits ? item?.activeSince : null;
}

/// The state, the time and the buttons are the same in a row and in a card.
class _Work extends StatelessWidget {
  const _Work({required this.work, required this.touch, required this.card});
  final ManagementRoomWork work;
  final bool touch;
  final bool card;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: colors.onSurfaceVariant,
    );
    final item = work.item;
    final state = item?.state;
    final quotaPause = item?.quotaPause;
    final handover = item?.handedOverTo;
    final (label, icon) = handover != null
        ? (
            managementText(context, 'Handed Over to {agent}', {
              'agent': handover.profileName,
            }),
            Icons.swap_horiz,
          )
        : quotaPause != null
        ? (
            managementQuotaWaitText(context, quotaPause),
            Icons.schedule_outlined,
          )
        : work.waits
        ? (
            item?.remote == null ? 'Waits for Your Answer' : 'Needs an Answer',
            Icons.notification_important_outlined,
          )
        : work.works || state == null
        ? ('Working', Icons.autorenew)
        : (managementWorkLabel(item!), managementAssignmentLook(state).$2);
    final tint = handover != null
        ? colors.onSurfaceVariant
        : quotaPause != null || work.waits
        ? ManagementColors.waiting
        : work.works
        ? ManagementColors.working
        : item == null
        ? colors.onSurfaceVariant
        : managementWorkTint(colors, item);
    final sign = Tooltip(
      message: handover != null || quotaPause != null
          ? label
          : managementText(context, label),
      child: work.waits || work.works
          ? ManagementBusySign(waits: work.waits)
          : Icon(icon, size: 12, color: tint),
    );
    final time = switch (work.since) {
      final since? => ManagementElapsed(since: since),
      _ when card => _when(
        context,
        item?.endedAt ?? item?.reportedAt ?? item?.updatedAt,
        muted,
      ),
      _ => null,
    };
    final buttons = [
      for (final (label, action) in [
        ('Check Again', work.actions.check),
        ('Stop', work.actions.stop),
        ('Close', work.actions.close),
        ('Reopen', work.actions.reopen),
        ('Open', work.actions.open),
      ])
        if (action != null) _button(theme, label, action),
    ];
    final asks = work.asks;
    if (!card) {
      final line = Text.rich(
        TextSpan(
          children: [
            TextSpan(
              text: work.name,
              style: TextStyle(
                color: work.waits ? ManagementColors.waiting : colors.onSurface,
                fontWeight: FontWeight.w500,
              ),
            ),
            if ((asks ?? work.title).isNotEmpty)
              TextSpan(text: ' · ${asks ?? work.title}'),
            if (handover != null)
              TextSpan(text: ' · $label')
            else if (quotaPause != null)
              TextSpan(
                text: ' · $label',
                style: const TextStyle(color: ManagementColors.waiting),
              ),
          ],
        ),
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: muted,
      );
      final place = work.place.isEmpty
          ? null
          : Tooltip(
              message: work.place,
              child: Text(
                work.place,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: muted,
              ),
            );
      final cache = work.cache == null
          ? null
          : ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 110),
              // Its tooltip tells the size.
              child: ManagementCacheTime(cache: work.cache!, sized: false),
            );
      return LayoutBuilder(
        builder: (context, size) {
          // Where it is narrow, the title and the buttons come first.
          final wide = size.maxWidth >= 560;
          final second = !wide && place != null;
          return Padding(
            padding: const EdgeInsets.symmetric(horizontal: 6),
            child: ConstrainedBox(
              constraints: BoxConstraints(minHeight: touch ? 40 : 28),
              child: Row(
                children: [
                  sign,
                  const SizedBox(width: 6),
                  Expanded(
                    flex: 3,
                    child: !second
                        ? line
                        : Padding(
                            padding: const EdgeInsets.symmetric(vertical: 4),
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.stretch,
                              mainAxisSize: MainAxisSize.min,
                              children: [
                                line,
                                Row(
                                  children: [
                                    Expanded(child: place),
                                    ?cache,
                                  ],
                                ),
                              ],
                            ),
                          ),
                  ),
                  if (wide && place != null) ...[
                    const SizedBox(width: 8),
                    Expanded(flex: 2, child: place),
                  ],
                  if (!second) ?cache,
                  if (time != null) ...[const SizedBox(width: 8), time],
                  if (handover != null && work.onOpenHandover != null)
                    TextButton.icon(
                      style: TextButton.styleFrom(
                        visualDensity: touch
                            ? VisualDensity.standard
                            : VisualDensity.compact,
                        padding: const EdgeInsets.symmetric(horizontal: 6),
                        minimumSize: touch
                            ? const Size(44, 44)
                            : const Size(0, 26),
                        tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                        textStyle: theme.textTheme.labelMedium,
                      ),
                      onPressed: work.onOpenHandover,
                      icon: const Icon(Icons.swap_horiz, size: 12),
                      label: Text(handover.profileName),
                    ),
                  ...buttons,
                ],
              ),
            ),
          );
        },
      );
    }
    final place = [
      work.name,
      work.place,
    ].where((part) => part.isNotEmpty).join(' · ');
    final said =
        asks ??
        switch (item?.error) {
          final error? => managementText(context, error),
          null => agentPreviewText(item?.report ?? ''),
        };
    return Container(
      padding: const EdgeInsets.all(8),
      decoration: BoxDecoration(
        color: colors.surfaceContainerLow,
        borderRadius: BorderRadius.circular(8),
        border: Border.all(
          color: work.waits ? ManagementColors.waiting : colors.outlineVariant,
        ),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          Row(
            children: [
              sign,
              const SizedBox(width: 6),
              Expanded(
                child: handover != null || quotaPause != null
                    ? Text(
                        label,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: muted?.copyWith(color: tint),
                      )
                    : ManagementText(
                        label,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: muted?.copyWith(color: tint),
                      ),
              ),
              if (time != null) ...[const SizedBox(width: 6), time],
            ],
          ),
          const SizedBox(height: 4),
          Text(
            work.title,
            maxLines: 2,
            overflow: TextOverflow.ellipsis,
            style: managementBody(context),
          ),
          Text(
            place,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: muted,
          ),
          if (work.cache case final cache?)
            Align(
              alignment: AlignmentDirectional.centerStart,
              child: ManagementCacheTime(cache: cache),
            ),
          for (final note in managementRenewalNotes(
            context,
            work.item?.renewal,
          ))
            Text(note, style: muted),
          if (said.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(top: 4),
              child: Text(
                said,
                maxLines: 3,
                overflow: TextOverflow.ellipsis,
                style: theme.textTheme.bodySmall,
              ),
            ),
          if (item?.from case final from?)
            Align(
              alignment: AlignmentDirectional.centerStart,
              child: ManagementHostLabel(from, from: true),
            ),
          if (ManagementRemoteState.of(item))
            Padding(
              padding: const EdgeInsets.only(top: 4),
              child: ManagementRemoteState(item!),
            ),
          if (handover != null && work.onOpenHandover != null)
            Align(
              alignment: AlignmentDirectional.centerStart,
              child: TextButton.icon(
                style: TextButton.styleFrom(
                  visualDensity: touch
                      ? VisualDensity.standard
                      : VisualDensity.compact,
                  padding: const EdgeInsets.symmetric(horizontal: 6),
                  minimumSize: touch ? const Size(44, 40) : const Size(0, 26),
                  tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                  textStyle: theme.textTheme.labelMedium,
                ),
                onPressed: work.onOpenHandover,
                icon: const Icon(Icons.swap_horiz, size: 14),
                label: Text(label),
              ),
            ),
          if (buttons.isNotEmpty)
            Wrap(alignment: WrapAlignment.end, children: buttons),
        ],
      ),
    );
  }

  Widget _button(ThemeData theme, String label, VoidCallback run) {
    final style = TextButton.styleFrom(
      // Compact density would take 8 off the height a finger needs.
      visualDensity: touch ? VisualDensity.standard : VisualDensity.compact,
      padding: const EdgeInsets.symmetric(horizontal: 8),
      minimumSize: touch ? const Size(44, 44) : const Size(0, 26),
      tapTargetSize: MaterialTapTargetSize.shrinkWrap,
      textStyle: theme.textTheme.labelMedium,
    );
    // Looking at the Agent needs no answer of the Host, the rest does.
    return label == 'Open'
        ? TextButton.icon(
            style: style,
            onPressed: run,
            iconAlignment: IconAlignment.end,
            icon: const Icon(Icons.arrow_outward, size: 12),
            label: switch (work.item?.remote) {
              final remote? => ManagementText(
                'Open On {name}',
                values: {'name': remote.hostName},
              ),
              null => ManagementText(label),
            },
          )
        : Builder(
            builder: (context) => TextButton(
              style: style,
              onPressed: ManagementLinkScope.offlineOf(context) ? null : run,
              child: ManagementText(label),
            ),
          );
  }

  static Widget? _when(BuildContext context, DateTime? at, TextStyle? style) {
    if (at == null) return null;
    final time = at.toLocal();
    final local = MaterialLocalizations.of(context);
    return Text(
      DateUtils.isSameDay(time, DateTime.now())
          ? local.formatTimeOfDay(
              TimeOfDay.fromDateTime(time),
              alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(
                context,
              ),
            )
          : local.formatShortMonthDay(time),
      style: style,
    );
  }
}

/// One line in the working list.
class ManagementRoomWorkRow extends StatelessWidget {
  const ManagementRoomWorkRow({
    super.key,
    required this.work,
    required this.touch,
  });
  final ManagementRoomWork work;
  final bool touch;

  @override
  Widget build(BuildContext context) =>
      _Work(work: work, touch: touch, card: false);
}

/// One card on the board.
class ManagementRoomWorkCard extends StatelessWidget {
  const ManagementRoomWorkCard({
    super.key,
    required this.work,
    required this.touch,
  });
  final ManagementRoomWork work;
  final bool touch;

  @override
  Widget build(BuildContext context) =>
      _Work(work: work, touch: touch, card: true);
}

/// Asks before an Agent is ended that works or left changes behind.
Future<bool> confirmManagementRoomClosing(
  BuildContext context,
  String name,
  ManagementRoomClosing answer,
) async {
  final locale = managementLocale(context);
  final theme = Theme.of(context);
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (context) => ManagementLocaleScope(
      locale: locale,
      child: Theme(
        data: theme,
        child: AlertDialog(
          title: ManagementText('Close {name}?', values: {'name': name}),
          content: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 420),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: 8,
              children: [
                if (answer.working)
                  const ManagementText(
                    'This Agent is still working, and its work ends now.',
                  ),
                // The Host asks only for one of the three reasons.
                if (!answer.working && answer.changes == 0)
                  const ManagementText(
                    'Git could not tell whether its worktree has uncommitted changes.',
                  ),
                if (answer.changes > 0)
                  ManagementText(
                    'Files with uncommitted changes in its worktree: {count}. They stay as they are.',
                    values: {'count': answer.changes},
                  ),
                const ManagementText(
                  'The conversation stays in the history and can be opened again.',
                ),
              ],
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.of(context).pop(false),
              child: const ManagementText('Cancel'),
            ),
            FilledButton(
              key: const Key('management-room-close-confirm'),
              onPressed: () => Navigator.of(context).pop(true),
              child: const ManagementText('Close'),
            ),
          ],
        ),
      ),
    ),
  );
  return confirmed ?? false;
}
