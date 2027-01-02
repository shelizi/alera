import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_localizations.dart';
import 'management_worker_pill.dart';

const int maxManagementDispatchOrderEntries = 20;

/// Mirrors the canonical agent ids and display names from `AGENT_DESCRIPTORS`.
const List<({String id, String name})> managementDispatchOrderAgents = [
  (id: 'codex', name: 'Codex'),
  (id: 'claude', name: 'Claude Code'),
  (id: 'copilot', name: 'GitHub Copilot'),
  (id: 'cursor', name: 'Cursor'),
  (id: 'agy', name: 'Antigravity'),
  (id: 'opencode', name: 'OpenCode'),
  (id: 'opencode2', name: 'OpenCode 2'),
  (id: 'pi', name: 'Pi'),
  (id: 'amp', name: 'Amp'),
  (id: 'grok', name: 'Grok Build'),
  (id: 'devin', name: 'Devin'),
  (id: 'fx', name: 'fx'),
  (id: 'vibe', name: 'Mistral Vibe'),
];

final managementLeadAgents = managementDispatchOrderAgents.where(
  (agent) => const {
    'codex',
    'claude',
    'agy',
    'devin',
    'pi',
    'grok',
    'vibe',
  }.contains(agent.id),
);

String managementDispatchAgentName(BuildContext context, String id) =>
    managementDispatchOrderAgents
        .where((agent) => agent.id == id)
        .firstOrNull
        ?.name ??
    id;

class ManagementDispatchOrderRowDraft {
  ManagementDispatchOrderRowDraft({
    required this.agent,
    String? model,
    String? effort,
    List<String> excludedWorkTypes = const [],
  }) : model = TextEditingController(text: model ?? ''),
       effort = TextEditingController(text: effort ?? ''),
       excluded = TextEditingController(text: excludedWorkTypes.join(', '));

  String agent;
  final TextEditingController model;
  final TextEditingController effort;
  final TextEditingController excluded;

  ManagementDispatchOrderEntry toEntry() {
    final trimmedModel = model.text.trim();
    final trimmedEffort = effort.text.trim();
    return ManagementDispatchOrderEntry(
      agent: agent,
      model: trimmedModel.isEmpty ? null : trimmedModel,
      effort: trimmedEffort.isEmpty ? null : trimmedEffort,
      excludedWorkTypes: excluded.text
          .split(',')
          .map((kind) => kind.trim())
          .where((kind) => kind.isNotEmpty)
          .toList(),
    );
  }

  void dispose() {
    model.dispose();
    effort.dispose();
    excluded.dispose();
  }
}

class ManagementDispatchOrderRow extends StatefulWidget {
  const ManagementDispatchOrderRow({
    super.key,
    required this.lead,
    required this.index,
    required this.count,
    required this.draft,
    required this.enabled,
    required this.onMoveUp,
    required this.onMoveDown,
    required this.onRemove,
    required this.onAgentChanged,
    required this.loadModels,
    this.showOrderButtons = true,
    this.dragHandle,
  });

  final bool lead;
  final int index;
  final int count;
  final ManagementDispatchOrderRowDraft draft;
  final bool enabled;
  final VoidCallback onMoveUp;
  final VoidCallback onMoveDown;
  final VoidCallback onRemove;
  final ValueChanged<String> onAgentChanged;
  final Future<ManagementAgentModels> Function(String agent) loadModels;
  final bool showOrderButtons;
  final Widget? dragHandle;

  @override
  State<ManagementDispatchOrderRow> createState() =>
      _ManagementDispatchOrderRowState();
}

class _ManagementDispatchOrderRowState
    extends State<ManagementDispatchOrderRow> {
  static const _default = '';
  static const _custom = '\u0000custom';

  ManagementAgentModels? _models;
  bool _loading = true;
  bool _failed = false;
  bool _modelCustom = false;
  bool _effortCustom = false;
  int _loadTurn = 0;
  late String _agent;

  @override
  void initState() {
    super.initState();
    _agent = widget.draft.agent;
    unawaited(_loadModels(widget.draft.agent));
  }

  @override
  void didUpdateWidget(covariant ManagementDispatchOrderRow oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (_agent != widget.draft.agent) {
      _agent = widget.draft.agent;
      _models = null;
      _loading = true;
      _failed = false;
      _modelCustom = false;
      _effortCustom = false;
      unawaited(_loadModels(widget.draft.agent));
    }
  }

  Future<void> _loadModels(String agent) async {
    final turn = ++_loadTurn;
    try {
      final models = await widget.loadModels(agent);
      if (!mounted || turn != _loadTurn) return;
      setState(() {
        _models = models;
        _loading = false;
      });
    } catch (_) {
      if (!mounted || turn != _loadTurn) return;
      setState(() {
        _models = null;
        _loading = false;
        _failed = true;
      });
    }
  }

  List<String> _effortsFor(ManagementAgentModels models, String model) {
    final known = models.models.where((item) => item.id == model).firstOrNull;
    return known?.efforts ?? models.efforts;
  }

  void _chooseModel(String value) {
    final draft = widget.draft;
    if (value == _custom) {
      setState(() => _modelCustom = true);
      return;
    }
    final previous = draft.model.text;
    setState(() {
      _modelCustom = false;
      draft.model.text = value;
      final models = _models;
      if (models != null && previous != value) {
        final model = models.models
            .where((item) => item.id == value)
            .firstOrNull;
        final efforts = model?.efforts ?? models.efforts;
        final effortsKnown =
            model?.efforts != null || models.efforts.isNotEmpty;
        if (effortsKnown &&
            draft.effort.text.isNotEmpty &&
            !efforts.contains(draft.effort.text)) {
          draft.effort.clear();
        }
      }
    });
  }

  Widget _input(
    BuildContext context,
    String key,
    String label,
    TextEditingController controller, {
    ValueChanged<String>? onChanged,
  }) => TextField(
    key: Key(key),
    controller: controller,
    enabled: widget.enabled,
    onChanged: onChanged,
    decoration: InputDecoration(
      labelText: managementText(context, label),
      isDense: true,
    ),
  );

  Widget _modelPicker(
    BuildContext context,
    String prefix,
    int index,
    String current,
  ) {
    final models = _models!;
    final known = models.models.any((item) => item.id == current);
    final items = <DropdownMenuItem<String>>[
      DropdownMenuItem(value: _default, child: ManagementText('Default')),
      if (current.isNotEmpty && !known)
        DropdownMenuItem(value: current, child: Text(current)),
      for (final model in models.models)
        DropdownMenuItem(value: model.id, child: Text(model.name)),
      if (!models.complete)
        DropdownMenuItem(
          value: _custom,
          child: ManagementText('Custom Model…'),
        ),
    ];
    final value = items.any((item) => item.value == current)
        ? current
        : _default;
    return DropdownButtonFormField<String>(
      key: Key('$prefix-model-$index'),
      initialValue: value,
      isExpanded: true,
      decoration: InputDecoration(
        labelText: managementText(context, 'Model (Optional)'),
        isDense: true,
      ),
      items: items,
      onChanged: widget.enabled
          ? (value) {
              if (value != null) _chooseModel(value);
            }
          : null,
    );
  }

  Widget _effortPicker(
    BuildContext context,
    String prefix,
    int index,
    String current,
  ) {
    final models = _models!;
    final model = widget.draft.model.text;
    final efforts = _effortsFor(models, model);
    final modelInfo = models.models
        .where((item) => item.id == model)
        .firstOrNull;
    final effortsKnown =
        modelInfo?.efforts != null || models.efforts.isNotEmpty;
    final items = <DropdownMenuItem<String>>[
      DropdownMenuItem(value: _default, child: ManagementText('Default')),
      if (current.isNotEmpty && !efforts.contains(current))
        DropdownMenuItem(value: current, child: Text(current)),
      for (final effort in efforts)
        DropdownMenuItem(
          value: effort,
          child: Text(managementEffortName(effort)),
        ),
      if (!effortsKnown)
        DropdownMenuItem(
          value: _custom,
          child: ManagementText('Custom Thinking Level…'),
        ),
    ];
    final value = items.any((item) => item.value == current)
        ? current
        : _default;
    return DropdownButtonFormField<String>(
      key: Key('$prefix-effort-$index'),
      initialValue: value,
      isExpanded: true,
      decoration: InputDecoration(
        labelText: managementText(context, 'Effort (Optional)'),
        isDense: true,
      ),
      items: items,
      onChanged: widget.enabled
          ? (value) {
              if (value == _custom) {
                setState(() => _effortCustom = true);
              } else if (value != null) {
                setState(() {
                  _effortCustom = false;
                  widget.draft.effort.text = value;
                });
              }
            }
          : null,
    );
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final lead = widget.lead;
    final index = widget.index;
    final count = widget.count;
    final draft = widget.draft;
    final enabled = widget.enabled;
    final prefix = lead ? 'management-lead-order' : 'management-dispatch-order';
    final agents = lead ? managementLeadAgents : managementDispatchOrderAgents;
    final known = agents.any((item) => item.id == draft.agent);
    final needsCustom = _failed || _models?.choosesModel != true;
    final status = _loading
        ? 'Loading models…'
        : _failed
        ? 'Could not load model choices. This Host may not support model detection; enter values manually.'
        : _models?.choosesModel != true
        ? 'This Agent does not support model selection. Existing values are preserved.'
        : _models?.problem != null
        ? 'Some model choices could not be detected. You can enter a custom value.'
        : null;
    return Container(
      key: Key('$prefix-row-$index'),
      padding: const EdgeInsets.all(8),
      decoration: BoxDecoration(
        border: Border.all(color: theme.colorScheme.outlineVariant),
        borderRadius: BorderRadius.circular(8),
      ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: 8,
        children: [
          Row(
            spacing: 4,
            children: [
              ?widget.dragHandle,
              Text('${index + 1}.', style: theme.textTheme.labelMedium),
              Expanded(
                child: DropdownButtonFormField<String>(
                  key: Key('$prefix-agent-$index'),
                  initialValue: draft.agent,
                  isExpanded: true,
                  decoration: InputDecoration(
                    labelText: managementText(context, 'Agent'),
                    isDense: true,
                  ),
                  items: [
                    for (final item in agents)
                      DropdownMenuItem(value: item.id, child: Text(item.name)),
                    if (!known)
                      DropdownMenuItem(
                        value: draft.agent,
                        child: Text(draft.agent),
                      ),
                  ],
                  onChanged: enabled
                      ? (value) {
                          if (value != null) widget.onAgentChanged(value);
                        }
                      : null,
                ),
              ),
              if (widget.showOrderButtons) ...[
                IconButton(
                  key: Key('$prefix-up-$index'),
                  tooltip: managementText(context, 'Move Up'),
                  onPressed: enabled && index > 0 ? widget.onMoveUp : null,
                  icon: const Icon(Icons.arrow_upward, size: 18),
                ),
                IconButton(
                  key: Key('$prefix-down-$index'),
                  tooltip: managementText(context, 'Move Down'),
                  onPressed: enabled && index + 1 < count
                      ? widget.onMoveDown
                      : null,
                  icon: const Icon(Icons.arrow_downward, size: 18),
                ),
              ],
              IconButton(
                key: Key('$prefix-remove-$index'),
                tooltip: managementText(context, 'Remove'),
                onPressed: enabled ? widget.onRemove : null,
                icon: const Icon(Icons.delete_outline, size: 18),
              ),
            ],
          ),
          if (status != null)
            ManagementText(
              status,
              key: Key('$prefix-model-status-$index'),
              style: theme.textTheme.bodySmall?.copyWith(
                color: theme.colorScheme.onSurfaceVariant,
              ),
            ),
          Row(
            spacing: 8,
            children: [
              Expanded(
                child: _loading
                    ? DropdownButtonFormField<String>(
                        key: Key('$prefix-model-loading-$index'),
                        initialValue: draft.model.text.isEmpty
                            ? _default
                            : draft.model.text,
                        decoration: InputDecoration(
                          labelText: managementText(
                            context,
                            'Model (Optional)',
                          ),
                          isDense: true,
                        ),
                        items: [
                          DropdownMenuItem(
                            value: draft.model.text.isEmpty
                                ? _default
                                : draft.model.text,
                            child: draft.model.text.isEmpty
                                ? const ManagementText('Default')
                                : Text(draft.model.text),
                          ),
                        ],
                        onChanged: null,
                      )
                    : needsCustom || _modelCustom
                    ? _input(
                        context,
                        '$prefix-model-$index',
                        'Model (Optional)',
                        draft.model,
                        onChanged: (_) => setState(() {}),
                      )
                    : _modelPicker(context, prefix, index, draft.model.text),
              ),
              Expanded(
                child: _loading
                    ? DropdownButtonFormField<String>(
                        key: Key('$prefix-effort-loading-$index'),
                        initialValue: draft.effort.text.isEmpty
                            ? _default
                            : draft.effort.text,
                        decoration: InputDecoration(
                          labelText: managementText(
                            context,
                            'Effort (Optional)',
                          ),
                          isDense: true,
                        ),
                        items: [
                          DropdownMenuItem(
                            value: draft.effort.text.isEmpty
                                ? _default
                                : draft.effort.text,
                            child: draft.effort.text.isEmpty
                                ? const ManagementText('Default')
                                : Text(draft.effort.text),
                          ),
                        ],
                        onChanged: null,
                      )
                    : needsCustom || _effortCustom
                    ? _input(
                        context,
                        '$prefix-effort-$index',
                        'Effort (Optional)',
                        draft.effort,
                      )
                    : _effortPicker(context, prefix, index, draft.effort.text),
              ),
            ],
          ),
          if (!widget.lead)
            TextField(
              controller: draft.excluded,
              enabled: widget.enabled,
              decoration: const InputDecoration(
                label: ManagementText('Excluded Work Types'),
              ),
            ),
          if (!_loading && !needsCustom && (_modelCustom || _effortCustom))
            Align(
              alignment: AlignmentDirectional.centerStart,
              child: TextButton(
                onPressed: () => setState(() {
                  _modelCustom = false;
                  _effortCustom = false;
                }),
                child: const ManagementText('Choose From Detected Options'),
              ),
            ),
        ],
      ),
    );
  }
}
