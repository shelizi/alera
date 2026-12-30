import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_bot_schedule_editor.dart';
import 'management_bots_controller.dart';
import 'management_localizations.dart';

const _gap = 8.0;

String managementBotWhen(BuildContext context, DateTime time) {
  final local = time.toLocal();
  final words = MaterialLocalizations.of(context);
  return '${words.formatShortMonthDay(local)} '
      '${words.formatTimeOfDay(TimeOfDay.fromDateTime(local))}';
}

String managementBotTimingLabel(
  BuildContext context,
  ManagementBotTiming timing,
) {
  final time = MaterialLocalizations.of(context).formatTimeOfDay(
    TimeOfDay(hour: timing.hour % 24, minute: timing.minute % 60),
  );
  return switch (timing.frequency) {
    ManagementBotFrequency.hourly => managementText(
      context,
      'Every hour at minute {minute}',
      {'minute': timing.minute},
    ),
    ManagementBotFrequency.daily => managementText(
      context,
      'Every day at {time}',
      {'time': time},
    ),
    ManagementBotFrequency.weekdays => managementText(
      context,
      'Weekdays at {time}',
      {'time': time},
    ),
    ManagementBotFrequency.weekly => managementText(
      context,
      '{day} at {time}',
      {
        'day': managementText(
          context,
          managementBotWeekdays[(timing.weekday - 1) % 7],
        ),
        'time': time,
      },
    ),
    ManagementBotFrequency.once => managementBotWhen(
      context,
      timing.at ?? DateTime.now(),
    ),
    ManagementBotFrequency.countdown => managementText(context, 'Countdown'),
    ManagementBotFrequency.custom => timing.cron,
  };
}

String managementFormatCountdown(BuildContext context, int seconds) {
  if (seconds % 3600 == 0) {
    return '${seconds ~/ 3600} ${managementText(context, 'Hours')}';
  }
  if (seconds % 60 == 0) {
    return '${seconds ~/ 60} ${managementText(context, 'Minutes')}';
  }
  return '$seconds ${managementText(context, 'Seconds')}';
}

/// The schedules of one Bot. Creating and editing happens in place, so the
/// same view works in a dialog and as a phone page.
class ManagementBotSchedulesView extends StatefulWidget {
  const ManagementBotSchedulesView({
    super.key,
    required this.controller,
    required this.botId,
    required this.onOpenChat,
    this.canEdit = true,
  });

  final ManagementBotsController controller;
  final String botId;
  final ValueChanged<String> onOpenChat;
  final bool canEdit;

  @override
  State<ManagementBotSchedulesView> createState() =>
      _ManagementBotSchedulesViewState();
}

class _ManagementBotSchedulesViewState
    extends State<ManagementBotSchedulesView> {
  ManagementBotSchedule? _editing;
  bool _creating = false;
  bool _busy = false;
  String? _deleting;

  Future<bool> _run(Future<bool> Function() action) async {
    if (_busy) return false;
    setState(() => _busy = true);
    final done = await action();
    if (mounted) setState(() => _busy = false);
    return done;
  }

  Future<void> _save(ManagementBotSchedule item) async {
    if (await _run(() => widget.controller.saveSchedule(item)) && mounted) {
      setState(() {
        _editing = null;
        _creating = false;
      });
    }
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.controller,
    builder: (context, _) {
      final error = widget.controller.error;
      return Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (error != null)
            Padding(
              padding: const EdgeInsets.only(bottom: _gap),
              child: ManagementText(
                error,
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
            ),
          Flexible(
            child: _creating || _editing != null
                ? ManagementBotScheduleEditor(
                    key: ValueKey(_editing?.id),
                    botId: widget.botId,
                    original: _editing,
                    busy: _busy,
                    onCancel: () {
                      widget.controller.clearError();
                      setState(() {
                        _editing = null;
                        _creating = false;
                      });
                    },
                    onSave: (item) => unawaited(_save(item)),
                  )
                : _list(context),
          ),
        ],
      );
    },
  );

  Widget _list(BuildContext context) {
    final items = widget.controller.schedulesOf(widget.botId);
    final theme = Theme.of(context);
    return ListView(
      shrinkWrap: true,
      children: [
        ManagementText(
          'Runs start while Alera or its background Host is running on the computer. All runs of a schedule continue in one chat.',
          style: theme.textTheme.bodySmall,
        ),
        const SizedBox(height: _gap),
        if (items.isEmpty)
          const Padding(
            padding: EdgeInsets.symmetric(vertical: _gap * 2),
            child: ManagementText(
              'No schedules yet. Give this Bot a task to do on its own.',
            ),
          ),
        for (final item in items) _card(context, item),
        if (widget.canEdit)
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: FilledButton.icon(
              key: const Key('management-bot-schedule-new'),
              onPressed: _busy
                  ? null
                  : () {
                      widget.controller.clearError();
                      setState(() => _creating = true);
                    },
              icon: const Icon(Icons.add),
              label: const ManagementText('New Schedule'),
            ),
          ),
      ],
    );
  }

  Widget _card(BuildContext context, ManagementBotSchedule item) {
    final theme = Theme.of(context);
    final problem =
        item.lastResult == ManagementBotRunResult.failed ||
        item.lastResult == ManagementBotRunResult.needsYou;
    final last = switch (item.lastResult) {
      null => null,
      ManagementBotRunResult.running => 'Running now',
      ManagementBotRunResult.needsYou => 'Waiting for your answer in the chat',
      ManagementBotRunResult.done => 'Last run finished',
      ManagementBotRunResult.failed => 'Last run failed',
      ManagementBotRunResult.missed =>
        'Last run was missed because the Host was not running',
    };
    final next = item.enabled ? item.nextRunAt : null;
    return Card(
      key: ValueKey('management-bot-schedule-${item.id}'),
      margin: const EdgeInsets.only(bottom: _gap),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(_gap * 1.5, _gap, _gap, _gap / 2),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                Expanded(
                  child: Text(item.name, style: theme.textTheme.titleSmall),
                ),
                if (widget.canEdit)
                  Semantics(
                    label: managementText(context, 'Schedule On'),
                    child: Switch(
                      value: item.enabled,
                      onChanged: _busy
                          ? null
                          : (value) => unawaited(
                              _run(
                                () => widget.controller.saveSchedule(
                                  item,
                                  enabled: value,
                                ),
                              ),
                            ),
                    ),
                  ),
              ],
            ),
            Text(managementBotTimingLabel(context, item.timing)),
            if (item.countdownSeconds case final seconds?)
              ManagementText(
                'Countdown · {duration}',
                values: {
                  'duration': managementFormatCountdown(context, seconds),
                },
                style: theme.textTheme.bodySmall,
              ),
            if (item.deliverToGroupChat)
              ManagementText(
                'Group Chat Reminder',
                style: theme.textTheme.bodySmall?.copyWith(
                  color: theme.colorScheme.primary,
                ),
              ),
            if (next != null)
              ManagementText(
                'Next: {time}',
                values: {'time': managementBotWhen(context, next)},
                style: theme.textTheme.bodySmall,
              ),
            if (last != null)
              Text(
                [
                  managementText(context, last),
                  if (item.lastRunAt case final at?)
                    managementBotWhen(context, at),
                  if (item.lastError case final reason?)
                    managementText(context, reason),
                ].join(' · '),
                style: theme.textTheme.bodySmall?.copyWith(
                  color: problem ? theme.colorScheme.error : null,
                ),
              ),
            Wrap(
              children: _deleting == item.id
                  ? [
                      TextButton(
                        onPressed: () => setState(() => _deleting = null),
                        child: const ManagementText('Keep Schedule'),
                      ),
                      TextButton(
                        onPressed: _busy
                            ? null
                            : () => unawaited(
                                _run(
                                  () =>
                                      widget.controller.deleteSchedule(item.id),
                                ),
                              ),
                        child: ManagementText(
                          'Delete Schedule',
                          style: TextStyle(color: theme.colorScheme.error),
                        ),
                      ),
                    ]
                  : [
                      if (item.sessionId case final chat?)
                        TextButton(
                          onPressed: () => widget.onOpenChat(chat),
                          child: const ManagementText('Open Chat'),
                        ),
                      if (widget.canEdit) ...[
                        TextButton(
                          onPressed:
                              _busy ||
                                  item.lastResult ==
                                      ManagementBotRunResult.running
                              ? null
                              : () => unawaited(
                                  _run(
                                    () =>
                                        widget.controller.runSchedule(item.id),
                                  ),
                                ),
                          child: const ManagementText('Run Now'),
                        ),
                        TextButton(
                          onPressed: _busy
                              ? null
                              : () {
                                  widget.controller.clearError();
                                  setState(() => _editing = item);
                                },
                          child: const ManagementText('Edit'),
                        ),
                        TextButton(
                          onPressed: () => setState(() => _deleting = item.id),
                          child: const ManagementText('Delete'),
                        ),
                      ],
                    ],
            ),
          ],
        ),
      ),
    );
  }
}
