import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:uuid/uuid.dart';

import 'management_localizations.dart';

const _gap = 12.0;

const managementBotWeekdays = [
  'Monday',
  'Tuesday',
  'Wednesday',
  'Thursday',
  'Friday',
  'Saturday',
  'Sunday',
];

class ManagementBotScheduleEditor extends StatefulWidget {
  const ManagementBotScheduleEditor({
    super.key,
    required this.botId,
    required this.original,
    required this.busy,
    required this.onCancel,
    required this.onSave,
  });

  final String botId;
  final ManagementBotSchedule? original;
  final bool busy;
  final VoidCallback onCancel;
  final ValueChanged<ManagementBotSchedule> onSave;

  @override
  State<ManagementBotScheduleEditor> createState() =>
      _ManagementBotScheduleEditorState();
}

class _ManagementBotScheduleEditorState
    extends State<ManagementBotScheduleEditor> {
  /// Kept for retries, so a lost answer never creates a second schedule.
  late final _id = widget.original?.id ?? const Uuid().v4();
  late final _timing = widget.original?.timing;
  late final _name = TextEditingController(text: widget.original?.name ?? '');
  late final _prompt = TextEditingController(
    text: widget.original?.prompt ?? '',
  );
  late final _cron = TextEditingController(
    text: _timing?.frequency == ManagementBotFrequency.custom
        ? _timing!.cron
        : '0 9 * * 1-5',
  );
  late var _frequency = _timing?.frequency ?? ManagementBotFrequency.daily;
  late var _weekday = _timing?.weekday ?? DateTime.monday;
  late var _time = TimeOfDay(
    hour: _timing?.at?.hour ?? _timing?.hour ?? 9,
    minute: _timing?.at?.minute ?? _timing?.minute ?? 0,
  );
  late var _date = _timing?.at ?? DateTime.now().add(const Duration(days: 1));

  @override
  void dispose() {
    _name.dispose();
    _prompt.dispose();
    _cron.dispose();
    super.dispose();
  }

  bool get _ready =>
      !widget.busy &&
      _name.text.trim().isNotEmpty &&
      _prompt.text.trim().isNotEmpty &&
      (_frequency != ManagementBotFrequency.custom ||
          _cron.text.trim().isNotEmpty);

  void _submit() => widget.onSave(
    ManagementBotSchedule(
      id: _id,
      botId: widget.botId,
      name: _name.text.trim(),
      prompt: _prompt.text.trim(),
      timing: ManagementBotTiming(
        frequency: _frequency,
        hour: _time.hour,
        minute: _time.minute,
        weekday: _weekday,
        at: DateTime(
          _date.year,
          _date.month,
          _date.day,
          _time.hour,
          _time.minute,
        ),
        cron: _cron.text,
        timezone: _timing?.timezone ?? '',
        limits: _timing?.limits ?? const {},
      ),
      // Editing a finished one-time schedule is meant to run it again.
      enabled:
          widget.original == null ||
          widget.original!.enabled ||
          _frequency == ManagementBotFrequency.once,
    ),
  );

  Future<void> _pickTime() async {
    final picked = await showTimePicker(context: context, initialTime: _time);
    if (picked != null && mounted) setState(() => _time = picked);
  }

  Future<void> _pickDate() async {
    final now = DateTime.now();
    final picked = await showDatePicker(
      context: context,
      initialDate: _date.isBefore(now) ? now : _date,
      firstDate: now,
      lastDate: DateTime(now.year + 5),
    );
    if (picked != null && mounted) setState(() => _date = picked);
  }

  InputDecoration _decoration(String label) =>
      InputDecoration(labelText: managementText(context, label));

  @override
  Widget build(BuildContext context) {
    final words = MaterialLocalizations.of(context);
    final zone = _timing?.timezone ?? '';
    return SingleChildScrollView(
      padding: const EdgeInsets.only(top: _gap / 2),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: _gap,
        children: [
          TextField(
            key: const Key('management-bot-schedule-name'),
            controller: _name,
            maxLength: 80,
            decoration: _decoration('Schedule Name').copyWith(counterText: ''),
            onChanged: (_) => setState(() {}),
          ),
          TextField(
            key: const Key('management-bot-schedule-task'),
            controller: _prompt,
            maxLength: 8000,
            minLines: 3,
            maxLines: 8,
            decoration: _decoration('What the Bot Should Do')
                .copyWith(alignLabelWithHint: true, counterText: ''),
            onChanged: (_) => setState(() {}),
          ),
          DropdownButtonFormField<ManagementBotFrequency>(
            key: const Key('management-bot-schedule-frequency'),
            initialValue: _frequency,
            isExpanded: true,
            decoration: _decoration('Repeat'),
            items: [
              for (final value in ManagementBotFrequency.values)
                DropdownMenuItem(
                  value: value,
                  child: ManagementText(switch (value) {
                    ManagementBotFrequency.hourly => 'Every Hour',
                    ManagementBotFrequency.daily => 'Every Day',
                    ManagementBotFrequency.weekdays => 'Weekdays',
                    ManagementBotFrequency.weekly => 'Every Week',
                    ManagementBotFrequency.once => 'Once',
                    ManagementBotFrequency.custom => 'Custom',
                  }),
                ),
            ],
            onChanged: (value) =>
                setState(() => _frequency = value ?? _frequency),
          ),
          if (_frequency == ManagementBotFrequency.weekly)
            DropdownButtonFormField<int>(
              initialValue: _weekday,
              isExpanded: true,
              decoration: _decoration('Day'),
              items: [
                for (final (index, day) in managementBotWeekdays.indexed)
                  DropdownMenuItem(
                    value: index + 1,
                    child: ManagementText(day),
                  ),
              ],
              onChanged: (value) =>
                  setState(() => _weekday = value ?? _weekday),
            ),
          if (_frequency == ManagementBotFrequency.hourly)
            DropdownButtonFormField<int>(
              initialValue: _time.minute,
              isExpanded: true,
              decoration: _decoration('Minute'),
              items: [
                for (var minute = 0; minute < 60; minute++)
                  DropdownMenuItem(
                    value: minute,
                    child: Text(minute.toString().padLeft(2, '0')),
                  ),
              ],
              onChanged: (value) => setState(
                () => _time = _time.replacing(minute: value ?? _time.minute),
              ),
            )
          else if (_frequency == ManagementBotFrequency.custom)
            TextField(
              key: const Key('management-bot-schedule-cron'),
              controller: _cron,
              decoration: _decoration('Cron').copyWith(
                helperText: managementText(
                  context,
                  'Minute, hour, day of month, month and day of week.',
                ),
                helperMaxLines: 2,
              ),
              onChanged: (_) => setState(() {}),
            )
          else
            Wrap(
              spacing: _gap,
              runSpacing: _gap,
              children: [
                if (_frequency == ManagementBotFrequency.once)
                  OutlinedButton.icon(
                    onPressed: () => unawaited(_pickDate()),
                    icon: const Icon(Icons.calendar_today_outlined),
                    label: Text(words.formatMediumDate(_date)),
                  ),
                OutlinedButton.icon(
                  key: const Key('management-bot-schedule-time'),
                  onPressed: () => unawaited(_pickTime()),
                  icon: const Icon(Icons.schedule),
                  label: Text(words.formatTimeOfDay(_time)),
                ),
              ],
            ),
          if (_frequency != ManagementBotFrequency.once)
            zone.isEmpty
                ? ManagementText(
                    'Uses the time zone of the computer that runs Alera.',
                    style: Theme.of(context).textTheme.bodySmall,
                  )
                : ManagementText(
                    'Time zone: {zone}',
                    values: {'zone': zone},
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
          OverflowBar(
            alignment: MainAxisAlignment.end,
            spacing: _gap,
            children: [
              TextButton(
                onPressed: widget.busy ? null : widget.onCancel,
                child: const ManagementText('Cancel'),
              ),
              FilledButton(
                key: const Key('management-bot-schedule-save'),
                onPressed: _ready ? _submit : null,
                child: const ManagementText('Save Schedule'),
              ),
            ],
          ),
        ],
      ),
    );
  }
}
