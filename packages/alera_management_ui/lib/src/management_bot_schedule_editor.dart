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
  late final _countdownAmount = TextEditingController(
    text: _initialCountdownAmount(widget.original?.countdownSeconds),
  );
  late var _countdownUnit = _initialCountdownUnit(
    widget.original?.countdownSeconds,
  );
  late var _deliverToGroupChat = widget.original?.deliverToGroupChat ?? false;
  bool _deliverTouched = false;

  static int _initialCountdownUnit(int? seconds) {
    if (seconds == null || seconds <= 0) return 60;
    if (seconds % 3600 == 0) return 3600;
    if (seconds % 60 == 0) return 60;
    return 1;
  }

  static String _initialCountdownAmount(int? seconds) {
    if (seconds == null || seconds <= 0) return '15';
    final unit = _initialCountdownUnit(seconds);
    return '${seconds ~/ unit}';
  }

  int? get _countdownTotalSeconds {
    final amount = int.tryParse(_countdownAmount.text.trim());
    if (amount == null || amount <= 0) return null;
    final total = amount * _countdownUnit;
    return total >= 1 && total <= 30 * 24 * 3600 ? total : null;
  }

  @override
  void dispose() {
    _name.dispose();
    _prompt.dispose();
    _cron.dispose();
    _countdownAmount.dispose();
    super.dispose();
  }

  bool get _ready =>
      !widget.busy &&
      _name.text.trim().isNotEmpty &&
      _prompt.text.trim().isNotEmpty &&
      (_frequency != ManagementBotFrequency.custom ||
          _cron.text.trim().isNotEmpty) &&
      (_frequency != ManagementBotFrequency.countdown ||
          _countdownTotalSeconds != null);

  void _submit() {
    final countdownSeconds = _frequency == ManagementBotFrequency.countdown
        ? _countdownTotalSeconds
        : null;
    final targetAt = _frequency == ManagementBotFrequency.countdown
        ? DateTime.now().add(Duration(seconds: countdownSeconds!))
        : DateTime(
            _date.year,
            _date.month,
            _date.day,
            _time.hour,
            _time.minute,
          );
    widget.onSave(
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
          at: targetAt,
          cron: _cron.text,
          timezone: _timing?.timezone ?? '',
          limits: _timing?.limits ?? const {},
        ),
        // Editing a finished one-time or countdown schedule re-arms it.
        enabled:
            widget.original == null ||
            widget.original!.enabled ||
            _frequency == ManagementBotFrequency.once ||
            _frequency == ManagementBotFrequency.countdown,
        deliverToGroupChat: _deliverToGroupChat,
        countdownSeconds: countdownSeconds,
      ),
    );
  }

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
                    ManagementBotFrequency.countdown => 'Countdown',
                    ManagementBotFrequency.custom => 'Custom',
                  }),
                ),
            ],
            onChanged: (value) => setState(() {
              _frequency = value ?? _frequency;
              if (widget.original == null &&
                  !_deliverTouched &&
                  _frequency == ManagementBotFrequency.countdown) {
                _deliverToGroupChat = true;
              }
            }),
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
          if (_frequency == ManagementBotFrequency.countdown)
            Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Expanded(
                  child: TextField(
                    key: const Key('management-bot-schedule-countdown'),
                    controller: _countdownAmount,
                    keyboardType: TextInputType.number,
                    decoration: _decoration('Duration').copyWith(
                      errorText: _countdownTotalSeconds == null
                          ? managementText(
                              context,
                              'Enter a countdown between 1 second and 30 days.',
                            )
                          : null,
                    ),
                    onChanged: (_) => setState(() {}),
                  ),
                ),
                const SizedBox(width: _gap),
                SizedBox(
                  width: 128,
                  child: DropdownButtonFormField<int>(
                    key: const Key('management-bot-schedule-countdown-unit'),
                    initialValue: _countdownUnit,
                    isExpanded: true,
                    items: const [
                      DropdownMenuItem(
                        value: 1,
                        child: ManagementText('Seconds'),
                      ),
                      DropdownMenuItem(
                        value: 60,
                        child: ManagementText('Minutes'),
                      ),
                      DropdownMenuItem(
                        value: 3600,
                        child: ManagementText('Hours'),
                      ),
                    ],
                    onChanged: (value) => setState(
                      () => _countdownUnit = value ?? _countdownUnit,
                    ),
                  ),
                ),
              ],
            )
          else if (_frequency == ManagementBotFrequency.hourly)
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
          if (_frequency != ManagementBotFrequency.once &&
              _frequency != ManagementBotFrequency.countdown)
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
          SwitchListTile(
            key: const Key('management-bot-schedule-group-chat'),
            contentPadding: EdgeInsets.zero,
            title: const ManagementText('Send to Group Chat'),
            subtitle: const ManagementText(
              'Timer reminders arrive in the group chat when the lead is free. Simultaneous ones are combined.',
            ),
            value: _deliverToGroupChat,
            onChanged: widget.busy
                ? null
                : (value) => setState(() {
                    _deliverTouched = true;
                    _deliverToGroupChat = value;
                  }),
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
