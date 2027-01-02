import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'management_localizations.dart';
import 'management_rooms_controller.dart';

/// How often the Host may turn to a Bot by itself, and which Agents it asks so
/// that their cache stays alive. Every change is saved at once.
Future<void> showManagementCheckSettings(
  BuildContext context, {
  required ManagementRoomsController rooms,
}) {
  // A route is outside of the locale around the group chat.
  final locale = managementLocale(context);
  return showDialog<void>(
    context: context,
    builder: (_) => ManagementLocaleScope(
      locale: locale,
      child: ManagementCheckSettings(rooms: rooms),
    ),
  );
}

class ManagementCheckSettings extends StatelessWidget {
  const ManagementCheckSettings({super.key, required this.rooms});
  final ManagementRoomsController rooms;

  void _set(Future<void> Function() change) =>
      unawaited(rooms.setChecks(change));

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: rooms,
    builder: (context, _) {
      final theme = Theme.of(context);
      final muted = theme.textTheme.bodySmall?.copyWith(
        color: theme.colorScheme.onSurfaceVariant,
      );
      final client = rooms.client;
      final keep = rooms.keepWarm;
      return AlertDialog(
        scrollable: true,
        insetPadding: const EdgeInsets.all(16),
        title: const ManagementText('Automatic Checks'),
        content: SizedBox(
          width: 460,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: 8,
            children: [
              if (rooms.wakesADay case final limit?)
                _row(
                  context,
                  title: 'Automatic Turns a Day',
                  detail: 'How often each Bot is told about its Agents without you. It then waits until tomorrow.',
                  field: ManagementNumberField(
                    key: const Key('management-wakes-a-day'),
                    value: limit,
                    min: 10,
                    max: 1000,
                    onChanged: (value) =>
                        _set(() => client.setBotWakesADay(value!)),
                  ),
                ),
              if (rooms.remindMinutes case final minutes?)
                _row(
                  context,
                  title: 'Remind the Lead of Reports After Minutes',
                  detail: 'When a report still waits for the lead to check, it is reminded, and again after the same time. A lead at work is left alone for 10 more minutes.',
                  field: ManagementNumberField(
                    key: const Key('management-remind-minutes'),
                    value: minutes,
                    min: 5,
                    max: 240,
                    onChanged: (value) =>
                        _set(() => client.setRoomReminder(value!)),
                  ),
                ),
              if (rooms.reportDelay case final delay?) ...[
                SwitchListTile(
                  key: const Key('management-combine-reports'),
                  contentPadding: EdgeInsets.zero,
                  title: const ManagementText('Combine Agent Reports'),
                  subtitle: const ManagementText(
                    'Finished reports wait for each other, and the lead is woken once for them.',
                  ),
                  value: delay.combineReports,
                  onChanged: (value) => _set(
                    () => client.setLeadReportDelay(combineReports: value),
                  ),
                ),
                _row(
                  context,
                  title: 'Longest Wait in Minutes',
                  detail: 'Counted from the first waiting report. Also applies to reminders that can wait.',
                  field: ManagementNumberField(
                    key: const Key('management-merge-minutes'),
                    value: delay.mergeMinutes,
                    min: 0,
                    max: 60,
                    enabled: delay.combineReports,
                    onChanged: (value) => _set(
                      () => client.setLeadReportDelay(mergeMinutes: value),
                    ),
                  ),
                ),
                _row(
                  context,
                  title: 'Send When This Many Reports Wait',
                  field: ManagementNumberField(
                    key: const Key('management-report-count'),
                    value: delay.reportCount,
                    min: 1,
                    max: 20,
                    enabled: delay.combineReports,
                    onChanged: (value) => _set(
                      () => client.setLeadReportDelay(reportCount: value),
                    ),
                  ),
                ),
                SwitchListTile(
                  key: const Key('management-todo-reports-now'),
                  contentPadding: EdgeInsets.zero,
                  title: const ManagementText(
                    'Send at Once When a Todo Is Waiting',
                  ),
                  value: delay.todoNow,
                  onChanged: delay.combineReports
                      ? (value) => _set(
                          () => client.setLeadReportDelay(todoNow: value),
                        )
                      : null,
                ),
                if (rooms.wakesToday case final day?)
                  ManagementText(
                    'Lead woken today: {count}. {reasons}',
                    values: {
                      'count': day.count,
                      'reasons': [
                        for (final MapEntry(:key, :value)
                            in day.reasons.entries)
                          '${managementText(context, _wakeReason(key))} $value',
                      ].join(', '),
                    },
                    style: muted,
                  ),
              ],
              if (keep != null) ...[
                SwitchListTile(
                  key: const Key('management-keep-warm'),
                  contentPadding: EdgeInsets.zero,
                  title: const ManagementText('Keep the Cache Alive'),
                  subtitle: const ManagementText(
                    'While work is open, Alera asks an Agent how things stand shortly before the provider drops its conversation. That finds stuck work and saves tokens.',
                  ),
                  value: keep.enabled,
                  onChanged: (value) =>
                      _set(() => client.setKeepWarm(enabled: value)),
                ),
                for (final agent in keep.agents)
                  _agent(context, client, agent, active: keep.enabled),
                ManagementText(
                  'Without a request for so many minutes, the Agent is asked. Where the time of its cache is unknown, only you can switch it on.',
                  style: muted,
                ),
                const Divider(),
                _row(
                  context,
                  title: 'Stop After Hours Without You',
                  field: ManagementNumberField(
                    key: const Key('management-keep-idle'),
                    value: keep.idleHours,
                    min: 1,
                    max: 24,
                    onChanged: (value) =>
                        _set(() => client.setKeepWarm(idleHours: value)),
                  ),
                ),
                _row(
                  context,
                  title: 'Check Silent Agents After Minutes',
                  detail:
                      'Tells the lead when an Agent works without a sign of life. '
                      'Keeping caches alive does not change this.',
                  field: ManagementNumberField(
                    key: const Key('management-keep-silent'),
                    value: keep.silentMinutes,
                    min: 5,
                    max: 120,
                    onChanged: (value) =>
                        _set(() => client.setKeepWarm(silentMinutes: value)),
                  ),
                ),
                ManagementText(
                  'Asked today: {count}. This does not use up the automatic turns.',
                  values: {'count': keep.checksToday},
                  style: muted,
                ),
              ],
              if (rooms.error case final error?)
                ManagementText(
                  error,
                  style: TextStyle(color: theme.colorScheme.error),
                ),
            ],
          ),
        ),
        actions: [
          FilledButton(
            onPressed: () => Navigator.of(context).pop(),
            child: const ManagementText('Close'),
          ),
        ],
      );
    },
  );

  Widget _agent(
    BuildContext context,
    ManagementAgentClient client,
    ManagementKeepWarmAgent agent, {
    required bool active,
  }) {
    final minutes = agent.minutes;
    return _row(
      context,
      name: agent.name,
      detail: agent.known
          ? null
          : minutes == null
          ? 'Its cache time is unknown. Enter the minutes first.'
          : 'Its cache time is unknown. This follows your setting.',
      field: Row(
        mainAxisSize: MainAxisSize.min,
        spacing: 8,
        children: [
          ManagementNumberField(
            key: ValueKey('management-keep-minutes-${agent.type}'),
            value: minutes,
            min: 2,
            max: 240,
            empties: true,
            onChanged: (value) =>
                _set(() => client.setAgentKeepWarmMinutes(agent.type, value)),
          ),
          Semantics(
            label: agent.name,
            child: Switch(
              key: ValueKey('management-keep-${agent.type}'),
              value: agent.enabled,
              onChanged: !active || minutes == null && !agent.enabled
                  ? null
                  : (value) => _set(
                      () => client.setAgentKeepWarm(agent.type, enabled: value),
                    ),
            ),
          ),
        ],
      ),
    );
  }

  Widget _row(
    BuildContext context, {
    String? title,
    String? name,
    String? detail,
    required Widget field,
  }) {
    final theme = Theme.of(context);
    return Row(
      children: [
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              if (title != null) ManagementText(title),
              if (name != null) Text(name),
              if (detail != null)
                ManagementText(
                  detail,
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: theme.colorScheme.onSurfaceVariant,
                  ),
                ),
            ],
          ),
        ),
        const SizedBox(width: 12),
        field,
      ],
    );
  }
}

String _wakeReason(String reason) => switch (reason) {
  'merged' => 'Collected Notices',
  'held' => 'Waiting Notices',
  'reported' => 'Report',
  'needsInput' || 'quotaMenuOpen' => 'Question or Approval',
  'failed' || 'lost' || 'uncertain' || 'stalled' || 'interrupted' => 'Problem',
  'checkRequested' => 'Check Requested',
  'schedule' => 'Schedule',
  _ => 'Other',
};

/// A whole number, saved when the field is left. What does not fit goes to the
/// nearest that does.
class ManagementNumberField extends StatefulWidget {
  const ManagementNumberField({
    super.key,
    required this.value,
    required this.min,
    required this.max,
    required this.onChanged,
    this.empties = false,
    this.enabled = true,
  });
  final bool enabled;
  final int? value;
  final int min;
  final int max;

  /// Whether an empty field means something: null, instead of the old number.
  final bool empties;
  final ValueChanged<int?> onChanged;

  @override
  State<ManagementNumberField> createState() => _ManagementNumberFieldState();
}

class _ManagementNumberFieldState extends State<ManagementNumberField> {
  late final _text = TextEditingController(text: _shown);
  final _focus = FocusNode();
  String get _shown => widget.value?.toString() ?? '';

  @override
  void initState() {
    super.initState();
    _focus.addListener(_left);
  }

  @override
  void didUpdateWidget(ManagementNumberField old) {
    super.didUpdateWidget(old);
    if (old.value != widget.value && !_focus.hasFocus) _text.text = _shown;
  }

  @override
  void dispose() {
    // A dialog that is closed takes the focus along without a word.
    if (_focus.hasFocus) _save();
    _focus.dispose();
    _text.dispose();
    super.dispose();
  }

  void _left() {
    if (_focus.hasFocus) return;
    final value = _save();
    _text.text = value?.toString() ?? '';
  }

  int? _save() {
    final entered = int.tryParse(_text.text)?.clamp(widget.min, widget.max);
    if (entered == widget.value) return widget.value;
    if (entered == null && !widget.empties) return widget.value;
    widget.onChanged(entered);
    return entered;
  }

  @override
  Widget build(BuildContext context) => SizedBox(
    width: 72,
    child: TextField(
      enabled: widget.enabled,
      controller: _text,
      focusNode: _focus,
      textAlign: TextAlign.end,
      keyboardType: TextInputType.number,
      inputFormatters: [
        FilteringTextInputFormatter.digitsOnly,
        LengthLimitingTextInputFormatter(4),
      ],
      decoration: InputDecoration(
        isDense: true,
        hintText: widget.empties ? '-' : null,
      ),
      onSubmitted: (_) => _focus.unfocus(),
    ),
  );
}
