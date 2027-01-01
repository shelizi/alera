import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_localizations.dart';
import 'management_transcript_line.dart';

IconData _icon(String kind) => switch (kind) {
  'report' => Icons.task_alt,
  'reply' => Icons.chat_bubble_outline,
  'needsYou' => Icons.front_hand_outlined,
  'check' => Icons.fact_check_outlined,
  'unaccepted' => Icons.hourglass_empty,
  'longRunning' || 'autoCheck' => Icons.schedule,
  'stalled' => Icons.pause_circle_outline,
  'shared' => Icons.group_outlined,
  'failed' => Icons.error_outline,
  'stopped' => Icons.stop_circle_outlined,
  'uncertain' => Icons.help_outline,
  'undelivered' => Icons.unsubscribe_outlined,
  'quotaPaused' || 'quota' => Icons.data_usage,
  'timer' => Icons.alarm,
  'todo' => Icons.checklist,
  'idle' => Icons.bedtime_outlined,
  'remoteWork' || 'peerWork' => Icons.computer,
  'typed' || 'terminalAnswer' || 'unconfirmedInput' => Icons.terminal,
  _ => Icons.notifications_none,
};

bool _wrong(String kind) =>
    kind == 'failed' || kind == 'stopped' || kind == 'uncertain';

String _name(String? agent) => agent == null || agent.isEmpty
    ? 'Agent'
    : '${agent[0].toUpperCase()}${agent.substring(1)}';

String _itemTitle(
  BuildContext context,
  ManagementReminder reminder,
  ManagementReminderItem item,
) {
  final values = <String, Object?>{
    'agent': _name(item.agent),
    'title': item.title ?? '',
    'count': item.count,
    'remaining': item.remaining,
  };
  final source = switch (item.kind) {
    'report' => '{agent} finished: {title}',
    'reply' => '{agent} replied: {title}',
    'needsYou' => '{agent} needs you: {title}',
    'check' => 'Check the report of {agent}: {title}',
    'unaccepted' => '{agent} waits for acceptance: {title}',
    'longRunning' => 'Scheduled check: {count} Agents running long',
    'stalled' => '{agent} has been silent: {title}',
    'shared' => '{agent} shares its worktree: {title}',
    'failed' => '{agent} could not start: {title}',
    'stopped' => '{agent} stopped early: {title}',
    'uncertain' => '{agent} is in an unknown state: {title}',
    'undelivered' => 'A message did not reach {agent}: {title}',
    'quotaPaused' => '{agent} is paused by its quota: {title}',
    'quota' => 'Quota reminder: {agent} has {remaining} left',
    'timer' => 'Timer: {title}',
    'todo' when item.count != null => 'Todo reminder: {count} open',
    'todo' => 'Todo reminder',
    'idle' => 'Idle Agent reminder',
    'remoteWork' => 'Work on another computer: {title}',
    'peerWork' => 'Work from another computer: {title}',
    'typed' => 'You typed to {agent}: {title}',
    'terminalAnswer' => 'You answered {agent} in its Terminal: {title}',
    'unconfirmedInput' =>
      'Input of unknown source in the Terminal of {agent}: {title}',
    'autoCheck' => 'Automatic check',
    _ => 'Background work ended',
  };
  if (item.kind == 'longRunning') {
    values['count'] = reminder.items
        .where((other) => other.kind == 'longRunning')
        .length;
  }
  return managementText(context, source, values);
}

/// What the message is, in one line.
String managementReminderTitle(
  BuildContext context,
  ManagementReminder? reminder,
) {
  if (reminder == null) {
    return managementText(context, 'Alera reported about workers');
  }
  final first = reminder.first;
  final title = _itemTitle(context, reminder, first);
  // The long running Agents are counted in their own title already.
  if (reminder.items.length == 1 ||
      reminder.items.every((item) => item.kind == 'longRunning')) {
    return title;
  }
  return managementText(context, '{title} ({count} in total)', {
    'title': title,
    'count': reminder.items.length,
  });
}

/// What stands behind a turn the Agent said nothing about. A report or a
/// reply is only known to be seen, not to be all right.
String managementQuietNote(ManagementReminder? reminder) =>
    reminder == null || reminder.routine
    ? 'Nothing to report'
    : 'Seen by the lead';

/// The line of a message of Alera. What reports something or needs somebody
/// stands out; a mere reminder is faint.
class ManagementReminderLine extends StatelessWidget {
  const ManagementReminderLine({
    super.key,
    required this.reminder,
    required this.touch,
    required this.open,
    required this.onTap,
    this.quiet = false,
    this.elapsed,
  });
  final ManagementReminder? reminder;
  final bool touch;
  final bool open;
  final VoidCallback onTap;

  /// The Agent had nothing to tell about it.
  final bool quiet;
  final Duration? elapsed;

  @override
  Widget build(BuildContext context) {
    final reminder = this.reminder;
    final kind = reminder?.first.kind;
    return ManagementTranscriptLine(
      label: managementReminderTitle(context, reminder),
      trailing: !quiet
          ? null
          : [
              managementText(context, managementQuietNote(reminder)),
              if (elapsed case final elapsed?) managementDuration(elapsed),
            ].join(' · '),
      icon: kind == null ? Icons.notifications_none : _icon(kind),
      strong: reminder != null && !reminder.routine,
      failed: kind != null && _wrong(kind),
      touch: touch,
      open: open,
      onTap: onTap,
    );
  }
}

/// Several quiet reminders that followed each other, in one line.
class ManagementRoutinesLine extends StatelessWidget {
  const ManagementRoutinesLine({
    super.key,
    required this.count,
    required this.latest,
    required this.touch,
    required this.open,
    required this.onTap,
  });
  final int count;

  /// When the last one was sent. Unknown with an earlier Host.
  final DateTime? latest;
  final bool touch;
  final bool open;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final at = latest?.toLocal();
    String two(int value) => value.toString().padLeft(2, '0');
    return ManagementTranscriptLine(
      label: managementText(
        context,
        'Checked {count} times, nothing to report',
        {'count': count},
      ),
      trailing: at == null
          ? null
          : managementText(context, 'Latest at {time}', {
              'time': '${two(at.hour)}:${two(at.minute)}',
            }),
      icon: Icons.done_all,
      touch: touch,
      open: open,
      onTap: onTap,
    );
  }
}
