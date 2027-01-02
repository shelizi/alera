import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_check_settings.dart';
import 'management_dispatch_order_editor.dart';
import 'management_lead_fresh_chat.dart';
import 'management_localizations.dart';
import 'management_rooms_controller.dart';

const managementLeadInstructions =
    "Answer short questions yourself. Do only quick work yourself and give long work, including tests, to an Agent. For a project, plan briefly, hand each part to a suitable Agent and check the result. Use an open Agent when it fits, otherwise start one, Claude if none is named. Check alera.list_agent_quotas before large tasks: skip Agents nearly out and use up weekly quotas before they reset.";

/// The Host counts UTF-16 units and refuses more.
const _maxInstructions = 500;

/// What the Host accepts. 0 is no limit.
const managementWorkerLimits = [2, 4, 6, 8, 0];

ManagementLeadDefaults managementLeadDefaults(BuildContext context) => (
  name: managementText(context, 'Lead'),
  instructions: managementText(context, managementLeadInstructions),
);

/// What the lead is told. Its Agent and model are chosen beside Send. Returns
/// the message to show, when the user asked for the source of a rule.
Future<String?> showManagementLeadSettings(
  BuildContext context, {
  required ManagementRoomsController rooms,
}) {
  // A route is outside of the locale around the group chat.
  final locale = managementLocale(context);
  return showDialog<String>(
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
  bool _sourceBlocked = false;
  late bool _asksFirst = _original?.asksFirst ?? false;
  late final bool? _knownRestriction = widget.rooms.restrictDispatch;
  late bool? _restrictDispatch = _knownRestriction;
  late final int? _knownLimit = widget.rooms.workerLimit;
  late int? _limit = _knownLimit;
  late final String? _knownReportFormat = widget.rooms.reportFormat;
  late String? _reportFormat = _knownReportFormat;
  late final List<ManagementDispatchOrderEntry>? _knownOrder =
      widget.rooms.dispatchOrder;
  late final List<ManagementDispatchOrderRowDraft> _orderRows = [
    for (final entry in _knownOrder ?? const <ManagementDispatchOrderEntry>[])
      ManagementDispatchOrderRowDraft(
        agent: entry.agent,
        model: entry.model,
        effort: entry.effort,
        excludedWorkTypes: entry.excludedWorkTypes,
      ),
  ];

  late final List<ManagementDispatchOrderEntry>? _knownLeadOrder =
      widget.rooms.leadOrder;
  late final List<ManagementDispatchOrderRowDraft> _leadRows = [
    for (final entry
        in _knownLeadOrder ?? const <ManagementDispatchOrderEntry>[])
      ManagementDispatchOrderRowDraft(
        agent: entry.agent,
        model: entry.model,
        effort: entry.effort,
      ),
  ];

  bool _saving = false;
  bool _failed = false;
  bool _invalidOrder = false;

  @override
  void dispose() {
    _instructions.dispose();
    for (final row in [..._orderRows, ..._leadRows]) {
      row.dispose();
    }
    super.dispose();
  }

  void _addOrderRow(List<ManagementDispatchOrderRowDraft> rows, bool lead) {
    final agents = lead ? managementLeadAgents : managementDispatchOrderAgents;
    final used = {for (final row in rows) row.agent};
    final agent = agents
        .firstWhere(
          (item) => !used.contains(item.id),
          orElse: () => agents.first,
        )
        .id;
    setState(() {
      rows.add(ManagementDispatchOrderRowDraft(agent: agent));
      _invalidOrder = false;
    });
  }

  void _moveOrderRow(
    List<ManagementDispatchOrderRowDraft> rows,
    int from,
    int to,
  ) {
    setState(() {
      final item = rows.removeAt(from);
      rows.insert(to, item);
      _invalidOrder = false;
    });
  }

  void _removeOrderRow(List<ManagementDispatchOrderRowDraft> rows, int index) {
    setState(() {
      rows.removeAt(index).dispose();
      _invalidOrder = false;
    });
  }

  void _close() {
    // Saving may end while the dialog is already on its way out.
    if (ModalRoute.of(context)?.isCurrent ?? false) Navigator.pop(context);
  }

  Future<void> _save() async {
    List<ManagementDispatchOrderEntry>? orderUpdate;
    if (_knownOrder case final known?) {
      final next = [for (final row in _orderRows) row.toEntry()];
      if (!validLocalDispatchOrder(next)) {
        setState(() {
          _invalidOrder = true;
          _failed = false;
        });
        return;
      }
      if (!sameDispatchOrder(next, known)) orderUpdate = next;
    }
    List<ManagementDispatchOrderEntry>? leadUpdate;
    if (_knownLeadOrder case final known?) {
      final next = [for (final row in _leadRows) row.toEntry()];
      if (!validLocalDispatchOrder(next)) {
        setState(() {
          _invalidOrder = true;
          _failed = false;
        });
        return;
      }
      if (!sameDispatchOrder(next, known)) leadUpdate = next;
    }
    setState(() {
      _saving = true;
      _failed = false;
      _invalidOrder = false;
    });
    final saved = await widget.rooms.saveLead(
      instructions: _instructions.text.trim(),
      asksFirst: _asksFirst,
      workerLimit: _limit == _knownLimit ? null : _limit,
      reportFormat: _reportFormat == _knownReportFormat ? null : _reportFormat,
      dispatchOrder: orderUpdate,
      restrictDispatch: _restrictDispatch == _knownRestriction
          ? null
          : _restrictDispatch,
      leadOrder: leadUpdate,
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
            if (_knownReportFormat != null)
              ListTile(
                contentPadding: EdgeInsets.zero,
                title: const ManagementText('Agent Report Format'),
                subtitle: const ManagementText(
                  'Outline (default) asks Agents for commit hash, key files, test results, and risks, adding details only when needed. Full keeps the existing format with no extra instructions.',
                ),
                trailing: DropdownButton<String>(
                  key: const Key('management-report-format'),
                  value: _reportFormat,
                  items: const [
                    DropdownMenuItem(
                      value: 'outline',
                      child: ManagementText('Outline'),
                    ),
                    DropdownMenuItem(
                      value: 'full',
                      child: ManagementText('Full'),
                    ),
                  ],
                  onChanged: _saving
                      ? null
                      : (value) => setState(() => _reportFormat = value),
                ),
              ),
            if (_knownLeadOrder != null)
              ManagementDispatchOrderEditor(
                lead: true,
                rows: _leadRows,
                enabled: !_saving,
                onAdd: () => _addOrderRow(_leadRows, true),
                onMoveUp: (index) => _moveOrderRow(_leadRows, index, index - 1),
                onMoveDown: (index) =>
                    _moveOrderRow(_leadRows, index, index + 1),
                onRemove: (index) => _removeOrderRow(_leadRows, index),
                onAgentChanged: (index, agent) => setState(() {
                  _leadRows[index].agent = agent;
                  _invalidOrder = false;
                }),
                loadModels: (agent) =>
                    widget.rooms.client.roomAgentModels('installed:$agent'),
              ),
            if (_restrictDispatch case final enabled?)
              SwitchListTile(
                title: const ManagementText('Only Dispatch Listed Agents'),
                value: enabled,
                onChanged: _saving
                    ? null
                    : (value) => setState(() => _restrictDispatch = value),
              ),
            if (_knownOrder != null)
              ManagementDispatchOrderEditor(
                rows: _orderRows,
                enabled: !_saving,
                onAdd: () => _addOrderRow(_orderRows, false),
                onMoveUp: (index) =>
                    _moveOrderRow(_orderRows, index, index - 1),
                onMoveDown: (index) =>
                    _moveOrderRow(_orderRows, index, index + 1),
                onRemove: (index) => _removeOrderRow(_orderRows, index),
                onAgentChanged: (index, agent) => setState(() {
                  _orderRows[index].agent = agent;
                  _invalidOrder = false;
                }),
                loadModels: (agent) =>
                    widget.rooms.client.roomAgentModels('installed:$agent'),
              ),
            ManagementFreshChatSettings(
              rooms: widget.rooms,
              onSource: (message) {
                // What was typed must not be lost to a link.
                if (_instructions.text == (_original?.instructions ?? '') &&
                    _asksFirst == (_original?.asksFirst ?? false) &&
                    _limit == _knownLimit) {
                  Navigator.of(context).pop(message);
                } else {
                  setState(() => _sourceBlocked = true);
                }
              },
            ),
            if (_sourceBlocked)
              const ManagementText(
                'Save or cancel your changes before you open the message.',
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
            if (_invalidOrder)
              ManagementText(
                'Duplicate entries or invalid model/effort values cannot be saved.',
                key: const Key('management-dispatch-order-error'),
                style: TextStyle(color: theme.colorScheme.error),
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
