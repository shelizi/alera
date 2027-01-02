import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_check_settings.dart';
import 'management_localizations.dart';

/// A title with an explanation, and what is entered at its end.
class ManagementSettingRow extends StatelessWidget {
  const ManagementSettingRow({
    super.key,
    this.title,
    this.name,
    this.detail,
    required this.field,
  });
  final String? title;

  /// A title that is not translated.
  final String? name;
  final String? detail;
  final Widget field;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Row(
      children: [
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              if (title case final title?) ManagementText(title),
              if (name case final name?) Text(name),
              if (detail case final detail?)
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

/// The four settings of combined Agent reports.
class ManagementReportDelayControls extends StatelessWidget {
  const ManagementReportDelayControls({
    super.key,
    required this.delay,
    required this.client,
    required this.change,
  });
  final ManagementReportDelay delay;
  final ManagementAgentClient client;

  /// Saves one change and reads the settings again.
  final void Function(Future<void> Function() change) change;

  @override
  Widget build(BuildContext context) {
    final on = delay.combineReports;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: 8,
      children: [
        SwitchListTile(
          key: const Key('management-combine-reports'),
          contentPadding: EdgeInsets.zero,
          title: const ManagementText('Combine Agent Reports'),
          subtitle: const ManagementText(
            'Finished reports wait for each other, and the lead is woken once for them.',
          ),
          value: on,
          onChanged: (value) =>
              change(() => client.setLeadReportDelay(combineReports: value)),
        ),
        ManagementSettingRow(
          title: 'Longest Wait in Minutes',
          detail: 'Counted from the first waiting report. Also applies to reminders that can wait.',
          field: ManagementNumberField(
            key: const Key('management-merge-minutes'),
            value: delay.mergeMinutes,
            min: 0,
            max: 60,
            enabled: on,
            onChanged: (value) =>
                change(() => client.setLeadReportDelay(mergeMinutes: value)),
          ),
        ),
        ManagementSettingRow(
          title: 'Send When This Many Reports Wait',
          field: ManagementNumberField(
            key: const Key('management-report-count'),
            value: delay.reportCount,
            min: 1,
            max: 20,
            enabled: on,
            onChanged: (value) =>
                change(() => client.setLeadReportDelay(reportCount: value)),
          ),
        ),
        SwitchListTile(
          key: const Key('management-todo-reports-now'),
          contentPadding: EdgeInsets.zero,
          title: const ManagementText('Send at Once When a Todo Is Waiting'),
          value: delay.todoNow,
          onChanged: on
              ? (value) =>
                    change(() => client.setLeadReportDelay(todoNow: value))
              : null,
        ),
      ],
    );
  }
}

/// The same settings for a settings page, which reads them itself. Shows
/// nothing while they cannot be read, and for an older Host.
class ManagementReportDelaySettings extends StatefulWidget {
  const ManagementReportDelaySettings({
    super.key,
    required this.client,
    this.frame,
  });
  final ManagementAgentClient client;

  /// How the page frames a group. By default a title above the settings.
  final Widget Function(BuildContext context, Widget controls)? frame;

  @override
  State<ManagementReportDelaySettings> createState() =>
      _ManagementReportDelaySettingsState();
}

class _ManagementReportDelaySettingsState
    extends State<ManagementReportDelaySettings> {
  ManagementReportDelay? _delay;
  String? _error;

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  Future<void> _read() async {
    try {
      final (_, room) = await widget.client.rooms();
      if (!mounted) return;
      setState(() {
        _delay = room != null && room.features.contains('reportDelay')
            ? room.reportDelay
            : null;
      });
    } catch (_) {
      // The page has its other settings, and these are also in the chat.
    }
  }

  Future<void> _change(Future<void> Function() change) async {
    String? error;
    try {
      await change();
    } catch (_) {
      error = 'The setting could not be changed. Try again.';
    }
    await _read();
    if (mounted) setState(() => _error = error);
  }

  @override
  Widget build(BuildContext context) {
    final delay = _delay;
    if (delay == null) return const SizedBox.shrink();
    final theme = Theme.of(context);
    final controls = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ManagementReportDelayControls(
          delay: delay,
          client: widget.client,
          change: (change) => unawaited(_change(change)),
        ),
        if (_error case final error?)
          ManagementText(
            error,
            style: TextStyle(color: theme.colorScheme.error),
          ),
      ],
    );
    return widget.frame?.call(context, controls) ??
        Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: 8,
          children: [
            ManagementText('Group Chat', style: theme.textTheme.titleSmall),
            controls,
          ],
        );
  }
}
