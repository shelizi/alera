import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_check_settings.dart';
import 'management_localizations.dart';
import 'management_rooms_controller.dart';

const managementLeadInstructions =
    "Answer short questions yourself. Do only quick work yourself and give long work, including tests, to an Agent. For a project, plan briefly, hand each part to a suitable Agent and check the result. Use an open Agent when it fits, otherwise start one, Claude if none is named. When you pass a message on, quote the user and add what to do, what is decided, and what the Agent needs. Before a large task, check alera.list_agent_quotas and skip an Agent that is nearly out.";

/// The Host counts UTF-16 units and refuses more.
const _maxInstructions = 500;

/// What the Host accepts. 0 is no limit.
const managementWorkerLimits = [2, 4, 6, 8, 0];

ManagementLeadDefaults managementLeadDefaults(BuildContext context) => (
  name: managementText(context, 'Lead'),
  instructions: managementText(context, managementLeadInstructions),
);

/// What the lead is told. Its Agent and model are chosen beside Send.
Future<void> showManagementLeadSettings(
  BuildContext context, {
  required ManagementRoomsController rooms,
}) {
  // A route is outside of the locale around the group chat.
  final locale = managementLocale(context);
  return showDialog<void>(
    context: context,
    // What was typed must not be lost to a click beside it.
    barrierDismissible: false,
    builder: (_) => ManagementLocaleScope(
      locale: locale,
      child: ManagementLeadSettings(rooms: rooms),
    ),
  );
}

class ManagementLeadSettings extends StatefulWidget {
  const ManagementLeadSettings({super.key, required this.rooms});
  final ManagementRoomsController rooms;

  @override
  State<ManagementLeadSettings> createState() => _ManagementLeadSettingsState();
}

class _ManagementLeadSettingsState extends State<ManagementLeadSettings> {
  /// Read once, so a refresh never replaces what is being entered.
  late final ManagementRoomLead? _original = widget.rooms.lead;
  late final _instructions = TextEditingController(
    text: _original?.instructions,
  );
  late bool _asksFirst = _original?.asksFirst ?? false;
  late final int? _knownLimit = widget.rooms.workerLimit;
  late int? _limit = _knownLimit;

  bool _saving = false;
  bool _failed = false;

  @override
  void dispose() {
    _instructions.dispose();
    super.dispose();
  }

  void _close() {
    // Saving may end while the dialog is already on its way out.
    if (ModalRoute.of(context)?.isCurrent ?? false) Navigator.pop(context);
  }

  Future<void> _save() async {
    setState(() {
      _saving = true;
      _failed = false;
    });
    final saved = await widget.rooms.saveLead(
      instructions: _instructions.text.trim(),
      asksFirst: _asksFirst,
      workerLimit: _limit == _knownLimit ? null : _limit,
    );
    if (!mounted) return;
    if (saved) return _close();
    setState(() {
      _saving = false;
      _failed = true;
    });
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return AlertDialog(
      scrollable: true,
      insetPadding: const EdgeInsets.all(16),
      title: const ManagementText('Lead Settings'),
      content: SizedBox(
        width: 460,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: 12,
          children: [
            _hint(
              context,
              'The lead gets every message that names nobody. You can still write to others with @.',
            ),
            if (widget.rooms.settingsNews case final device?)
              ManagementText(
                '{device} uploaded newer lead settings. Review them in Settings > Configuration Sync.',
                key: const Key('management-lead-news'),
                values: {'device': device},
                style: TextStyle(color: theme.colorScheme.primary),
              ),
            TextField(
              key: const Key('management-lead-instructions'),
              controller: _instructions,
              enabled: !_saving,
              maxLength: _maxInstructions,
              minLines: 3,
              maxLines: 6,
              decoration: InputDecoration(
                labelText: managementText(context, 'Instructions'),
                alignLabelWithHint: true,
              ),
              onChanged: (_) => setState(() {}),
            ),
            Align(
              alignment: AlignmentDirectional.centerStart,
              child: TextButton(
                onPressed: _saving
                    ? null
                    : () => setState(
                        () => _instructions.text = managementText(
                          context,
                          managementLeadInstructions,
                        ),
                      ),
                child: const ManagementText('Restore Default'),
              ),
            ),
            SwitchListTile(
              key: const Key('management-lead-asks'),
              contentPadding: EdgeInsets.zero,
              title: const ManagementText('Ask Before Starting Workers'),
              subtitle: const ManagementText(
                'The lead asks in the group chat and waits for your answer. This is an instruction to it, not a lock.',
              ),
              value: _asksFirst,
              onChanged: _saving
                  ? null
                  : (value) => setState(() => _asksFirst = value),
            ),
            if (_knownLimit != null)
              ListTile(
                contentPadding: EdgeInsets.zero,
                title: const ManagementText('Workers at the Same Time'),
                subtitle: const ManagementText(
                  'How many Agents the lead may have at work at once, counting only those it started. The same limit counts for each other Bot. When memory is low, it asks you before it starts another one.',
                ),
                trailing: DropdownButton<int>(
                  key: const Key('management-worker-limit'),
                  value: _limit,
                  items: [
                    for (final limit in managementWorkerLimits)
                      DropdownMenuItem(
                        value: limit,
                        child: limit == 0
                            ? const ManagementText('No Limit')
                            : Text('$limit'),
                      ),
                  ],
                  onChanged: _saving
                      ? null
                      : (value) => setState(() => _limit = value),
                ),
              ),
            if (widget.rooms.wakesADay != null || widget.rooms.keepWarm != null)
              Align(
                alignment: AlignmentDirectional.centerStart,
                child: TextButton.icon(
                  key: const Key('management-lead-checks'),
                  onPressed: () => unawaited(
                    showManagementCheckSettings(context, rooms: widget.rooms),
                  ),
                  icon: const Icon(Icons.autorenew, size: 16),
                  label: const ManagementText('Automatic Checks'),
                ),
              ),
            if (_failed)
              ManagementText(
                'The lead could not be changed. Wait until it has answered, then try again.',
                style: TextStyle(color: theme.colorScheme.error),
              ),
          ],
        ),
      ),
      actions: [
        TextButton(onPressed: _close, child: const ManagementText('Cancel')),
        FilledButton(
          key: const Key('management-lead-save'),
          onPressed: !_saving ? () => unawaited(_save()) : null,
          child: const ManagementText('Save'),
        ),
      ],
    );
  }

  Widget _hint(BuildContext context, String text) {
    final theme = Theme.of(context);
    return ManagementText(
      text,
      style: theme.textTheme.bodySmall?.copyWith(
        color: theme.colorScheme.onSurfaceVariant,
      ),
    );
  }
}
