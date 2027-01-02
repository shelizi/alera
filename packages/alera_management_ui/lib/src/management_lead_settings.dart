import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_check_settings.dart';
import 'management_dispatch_order_editor.dart';
import 'management_lead_fresh_chat.dart';
import 'management_localizations.dart';
import 'management_rooms_controller.dart';
import 'management_sub_page.dart';

const managementLeadInstructions =
    "Answer short questions yourself. Do only quick work yourself and give long work, including tests, to an Agent. For a project, plan briefly, hand each part to a suitable Agent and check the result. Use an open Agent when it fits, otherwise start one, Claude if none is named. Check alera.list_agent_quotas before large tasks: skip Agents nearly out and use up weekly quotas before they reset.";

/// The Host counts UTF-16 units and refuses more.
const _maxInstructions = 500;

/// What the Host accepts. 0 is no limit.
const managementWorkerLimits = [2, 4, 6, 8, 0];
const managementQuotaHandoverThresholds = [15, 30, 60, 120, 240];

/// Returns preset handover thresholds including [current] when it is custom.
List<int> managementQuotaHandoverThresholdOptions(int? current) => [
  ...managementQuotaHandoverThresholds,
  if (current != null && !managementQuotaHandoverThresholds.contains(current))
    current,
]..sort();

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
  late bool _asksFirst = _original?.asksFirst ?? false;
  late final bool? _knownRestriction = widget.rooms.restrictDispatch;
  late bool? _restrictDispatch = _knownRestriction;
  late final int? _knownLimit = widget.rooms.workerLimit;
  late int? _limit = _knownLimit;
  late final String? _knownReportFormat = widget.rooms.reportFormat;
  late String? _reportFormat = _knownReportFormat;
  late final bool? _knownQuotaAutoResume = widget.rooms.quotaAutoResume;
  late bool? _quotaAutoResume = _knownQuotaAutoResume;
  late final String? _knownQuotaHandover = widget.rooms.quotaHandover;
  late String? _quotaHandover = _knownQuotaHandover;
  late final int? _knownQuotaHandoverAfterMinutes =
      widget.rooms.quotaHandoverAfterMinutes;
  late int? _quotaHandoverAfterMinutes = _knownQuotaHandoverAfterMinutes;
  late final bool? _knownQuotaPacing = widget.rooms.quotaPacing;
  late bool? _quotaPacing = _knownQuotaPacing;
  late final Map<String, int>? _knownDiskThresholds =
      widget.rooms.diskSpaceThresholds;
  late final List<(TextEditingController, TextEditingController)> _diskRows = [
    for (final MapEntry(:key, :value)
        in (_knownDiskThresholds ?? const <String, int>{}).entries)
      (TextEditingController(text: key), TextEditingController(text: '$value')),
  ];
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
  bool _invalidDisk = false;

  @override
  void dispose() {
    _instructions.dispose();
    _orderChanges.dispose();
    for (final row in [..._orderRows, ..._leadRows]) {
      row.dispose();
    }
    for (final (drive, limit) in _diskRows) {
      drive.dispose();
      limit.dispose();
    }
    super.dispose();
  }

  Map<String, int>? _parseDiskThresholds() {
    final result = <String, int>{};
    for (final (driveCtrl, limitCtrl) in _diskRows) {
      final rawDrive = driveCtrl.text.trim();
      final rawLimit = limitCtrl.text.trim();
      if (rawDrive.isEmpty && rawLimit.isEmpty) continue;
      final normalized = rawDrive.toUpperCase();
      final letter = RegExp(r'^([A-Z]):?[\\/]?$').firstMatch(normalized);
      final limit = int.tryParse(rawLimit);
      if (letter == null || limit == null || limit < 0 || limit > 100000) {
        return null;
      }
      final key = '${letter.group(1)}:';
      if (result.containsKey(key)) return null;
      if (limit > 0) result[key] = limit;
    }
    final sorted = result.keys.toList()..sort();
    return {for (final key in sorted) key: result[key]!};
  }

  bool _sameDiskThresholds(Map<String, int> a, Map<String, int> b) {
    if (a.length != b.length) return false;
    for (final MapEntry(:key, :value) in a.entries) {
      if (b[key] != value) return false;
    }
    return true;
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

  /// Whether something entered here is not saved.
  bool _changed() {
    bool reordered(
      List<ManagementDispatchOrderEntry>? known,
      List<ManagementDispatchOrderRowDraft> rows,
    ) =>
        known != null &&
        !sameDispatchOrder([for (final row in rows) row.toEntry()], known);
    return _instructions.text != (_original?.instructions ?? '') ||
        _asksFirst != (_original?.asksFirst ?? false) ||
        _limit != _knownLimit ||
        _reportFormat != _knownReportFormat ||
        _quotaAutoResume != _knownQuotaAutoResume ||
        _quotaHandover != _knownQuotaHandover ||
        _quotaHandoverAfterMinutes != _knownQuotaHandoverAfterMinutes ||
        _quotaPacing != _knownQuotaPacing ||
        (_knownDiskThresholds != null &&
            (() {
              final next = _parseDiskThresholds();
              return next == null ||
                  !_sameDiskThresholds(next, _knownDiskThresholds);
            })()) ||
        _restrictDispatch != _knownRestriction ||
        reordered(_knownOrder, _orderRows) ||
        reordered(_knownLeadOrder, _leadRows);
  }

  /// The rows live here, so that leaving their page loses nothing.
  final _orderChanges = ValueNotifier(0);

  void _changeOrder(VoidCallback change) {
    change();
    _orderChanges.value++;
  }

  Widget _orderEditor(bool lead) {
    final rows = lead ? _leadRows : _orderRows;
    return ManagementDispatchOrderEditor(
      lead: lead,
      rows: rows,
      enabled: !_saving,
      onAdd: () => _changeOrder(() => _addOrderRow(rows, lead)),
      onMoveUp: (index) =>
          _changeOrder(() => _moveOrderRow(rows, index, index - 1)),
      onMoveDown: (index) =>
          _changeOrder(() => _moveOrderRow(rows, index, index + 1)),
      onRemove: (index) => _changeOrder(() => _removeOrderRow(rows, index)),
      onAgentChanged: (index, agent) => _changeOrder(
        () => setState(() {
          rows[index].agent = agent;
          _invalidOrder = false;
        }),
      ),
      loadModels: (agent) =>
          widget.rooms.client.roomAgentModels('installed:$agent'),
    );
  }

  Future<void> _openOrder(bool lead) async {
    final locale = managementLocale(context);
    await showDialog<void>(
      context: context,
      useSafeArea: false,
      builder: (_) => ManagementLocaleScope(
        locale: locale,
        child: ManagementSubPage(
          title: lead ? 'Lead Agent Order' : 'Dispatch Order',
          child: ListenableBuilder(
            listenable: _orderChanges,
            builder: (context, _) => SingleChildScrollView(
              padding: const EdgeInsets.all(16),
              child: _orderEditor(lead),
            ),
          ),
        ),
      ),
    );
    // Models and efforts were typed into the rows themselves.
    if (mounted) setState(() {});
  }

  Widget _orderSummary({required bool lead}) {
    final rows = lead ? _leadRows : _orderRows;
    final known = (lead ? _knownLeadOrder : _knownOrder)!;
    final entries = [for (final row in rows) row.toEntry()];
    return ManagementDispatchOrderSummary(
      lead: lead,
      agents: [
        for (final row in rows) managementDispatchAgentName(context, row.agent),
      ],
      changed: !sameDispatchOrder(entries, known),
      invalid: !validLocalDispatchOrder(entries),
      onOpen: () => unawaited(_openOrder(lead)),
    );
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
    Map<String, int>? diskUpdate;
    if (_knownDiskThresholds case final known?) {
      final next = _parseDiskThresholds();
      if (next == null) {
        setState(() {
          _invalidDisk = true;
          _failed = false;
        });
        return;
      }
      if (!_sameDiskThresholds(next, known)) diskUpdate = next;
    }
    setState(() {
      _saving = true;
      _failed = false;
      _invalidOrder = false;
      _invalidDisk = false;
    });
    final saved = await widget.rooms.saveLead(
      instructions: _instructions.text.trim(),
      asksFirst: _asksFirst,
      workerLimit: _limit == _knownLimit ? null : _limit,
      reportFormat: _reportFormat == _knownReportFormat ? null : _reportFormat,
      quotaAutoResume: _quotaAutoResume == _knownQuotaAutoResume
          ? null
          : _quotaAutoResume,
      quotaHandover: _quotaHandover == _knownQuotaHandover
          ? null
          : _quotaHandover,
      quotaHandoverAfterMinutes:
          _quotaHandoverAfterMinutes == _knownQuotaHandoverAfterMinutes
          ? null
          : _quotaHandoverAfterMinutes,
      quotaPacing: _quotaPacing == _knownQuotaPacing ? null : _quotaPacing,
      diskSpaceThresholds: diskUpdate,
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
    final content = Column(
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
                DropdownMenuItem(value: 'full', child: ManagementText('Full')),
              ],
              onChanged: _saving
                  ? null
                  : (value) => setState(() => _reportFormat = value),
            ),
          ),
        if (_knownQuotaAutoResume != null)
          SwitchListTile(
            key: const Key('management-quota-auto-resume'),
            contentPadding: EdgeInsets.zero,
            title: const ManagementText('Auto-Resume After Quota Reset'),
            subtitle: const ManagementText(
              'When enabled, paused Agents resume automatically once quota recovers or reset time passes. When disabled, Alera only notifies you.',
            ),
            value: _quotaAutoResume ?? true,
            onChanged: _saving
                ? null
                : (value) => setState(() => _quotaAutoResume = value),
          ),
        if (_knownQuotaPacing != null)
          SwitchListTile(
            key: const Key('management-quota-pacing'),
            contentPadding: EdgeInsets.zero,
            title: const ManagementText('Quota Pacing'),
            subtitle: const ManagementText(
              'When enabled, auto-dispatch pushes Agents over their daily target behind and pulls behind-pace Agents resetting soon forward. Dispatch Order, allowlists, and named Agents always take precedence.',
            ),
            value: _quotaPacing ?? true,
            onChanged: _saving
                ? null
                : (value) => setState(() => _quotaPacing = value),
          ),
        if (_knownQuotaHandover != null)
          ListTile(
            contentPadding: EdgeInsets.zero,
            title: const ManagementText('Quota Handover'),
            subtitle: const ManagementText(
              'When quota reset takes longer than the threshold (or 30 minutes with unknown reset time), hand the work over to another available Agent from Dispatch Order.',
            ),
            trailing: DropdownButton<String>(
              key: const Key('management-quota-handover'),
              value: _quotaHandover,
              items: const [
                DropdownMenuItem(value: 'off', child: ManagementText('Off')),
                DropdownMenuItem(
                  value: 'askLead',
                  child: ManagementText('Ask Lead'),
                ),
                DropdownMenuItem(value: 'auto', child: ManagementText('Auto')),
              ],
              onChanged: _saving
                  ? null
                  : (value) => setState(() => _quotaHandover = value),
            ),
          ),
        if (_knownQuotaHandoverAfterMinutes != null && _quotaHandover != 'off')
          ListTile(
            contentPadding: EdgeInsets.zero,
            title: const ManagementText('Hand Over Threshold'),
            trailing: DropdownButton<int>(
              key: const Key('management-quota-handover-threshold'),
              value: _quotaHandoverAfterMinutes,
              items: [
                for (final minutes in managementQuotaHandoverThresholdOptions(
                  _quotaHandoverAfterMinutes,
                ))
                  DropdownMenuItem(
                    value: minutes,
                    child: ManagementText(
                      '{minutes} min',
                      values: {'minutes': minutes},
                    ),
                  ),
              ],
              onChanged: _saving
                  ? null
                  : (value) =>
                        setState(() => _quotaHandoverAfterMinutes = value),
            ),
          ),
        if (_knownLeadOrder != null) _orderSummary(lead: true),
        if (_restrictDispatch case final enabled?)
          SwitchListTile(
            contentPadding: EdgeInsets.zero,
            title: const ManagementText('Only Dispatch Listed Agents'),
            value: enabled,
            onChanged: _saving
                ? null
                : (value) => setState(() => _restrictDispatch = value),
          ),
        if (_knownOrder != null) _orderSummary(lead: false),
        if (_knownDiskThresholds != null) ...[
          const ManagementText(
            'Disk Space Reminders',
            style: TextStyle(fontWeight: FontWeight.w500),
          ),
          _hint(
            context,
            'Remind the lead when a drive drops below its GB limit while starting work.',
          ),
          for (var i = 0; i < _diskRows.length; i++)
            Row(
              children: [
                SizedBox(
                  width: 90,
                  child: TextField(
                    key: Key('management-disk-drive-$i'),
                    controller: _diskRows[i].$1,
                    enabled: !_saving,
                    decoration: InputDecoration(
                      labelText: managementText(context, 'Drive'),
                      hintText: 'C:',
                    ),
                    onChanged: (_) => setState(() => _invalidDisk = false),
                  ),
                ),
                const SizedBox(width: 8),
                Expanded(
                  child: TextField(
                    key: Key('management-disk-limit-$i'),
                    controller: _diskRows[i].$2,
                    enabled: !_saving,
                    keyboardType: TextInputType.number,
                    decoration: InputDecoration(
                      labelText: managementText(context, 'GB'),
                    ),
                    onChanged: (_) => setState(() => _invalidDisk = false),
                  ),
                ),
                IconButton(
                  tooltip: managementText(context, 'Remove Drive'),
                  onPressed: _saving
                      ? null
                      : () => setState(() {
                          final (drive, limit) = _diskRows.removeAt(i);
                          drive.dispose();
                          limit.dispose();
                          _invalidDisk = false;
                        }),
                  icon: const Icon(Icons.delete_outline, size: 18),
                ),
              ],
            ),
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: TextButton.icon(
              key: const Key('management-disk-add'),
              onPressed: _saving
                  ? null
                  : () => setState(() {
                      _diskRows.add((
                        TextEditingController(),
                        TextEditingController(),
                      ));
                      _invalidDisk = false;
                    }),
              icon: const Icon(Icons.add, size: 16),
              label: const ManagementText('Add Drive'),
            ),
          ),
          if (_invalidDisk)
            ManagementText(
              'Enter a drive letter (like C:) and a non-negative GB limit.',
              key: const Key('management-disk-error'),
              style: TextStyle(color: theme.colorScheme.error),
            ),
        ],
        ManagementFreshChatSettings(
          rooms: widget.rooms,
          sourceBlocked: _changed,
          // What was typed must not be lost to a link.
          onSource: (message) => Navigator.of(context).pop(message),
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
    );
    final actions = <Widget>[
      TextButton(onPressed: _close, child: const ManagementText('Cancel')),
      FilledButton(
        key: const Key('management-lead-save'),
        onPressed: !_saving ? () => unawaited(_save()) : null,
        child: const ManagementText('Save'),
      ),
    ];
    if (managementFullScreen(context)) {
      return Dialog.fullscreen(
        child: SafeArea(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(16, 12, 16, 8),
                child: ManagementText(
                  'Lead Settings',
                  style: theme.textTheme.titleMedium,
                ),
              ),
              Expanded(
                child: SingleChildScrollView(
                  padding: const EdgeInsets.symmetric(horizontal: 16),
                  child: content,
                ),
              ),
              // Saving stays in reach however long the settings are.
              Padding(
                padding: const EdgeInsets.all(12),
                child: OverflowBar(
                  alignment: MainAxisAlignment.end,
                  spacing: 8,
                  children: actions,
                ),
              ),
            ],
          ),
        ),
      );
    }
    return AlertDialog(
      scrollable: true,
      insetPadding: const EdgeInsets.all(16),
      title: const ManagementText('Lead Settings'),
      content: SizedBox(width: 460, child: content),
      actions: actions,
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
