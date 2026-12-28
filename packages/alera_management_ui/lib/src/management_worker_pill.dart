import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_agent_options.dart';
import 'management_agent_picker.dart';
import 'management_bot_labels.dart';
import 'management_localizations.dart';

/// Agents name their thinking levels in English, also in their own programs.
String managementEffortName(String level) => switch (level) {
  '' => '',
  'xhigh' => 'Extra High',
  _ => '${level[0].toUpperCase()}${level.substring(1)}',
};

/// The model and the thinking level of an Agent that starts with a message.
/// They count for this one start, so they are not part of any setting.
class ManagementWorkerPill extends StatelessWidget {
  const ManagementWorkerPill({
    super.key,
    required this.agent,
    required this.choice,
    required this.touch,
    required this.load,
    required this.onChosen,
    this.agentIcon,
  });
  final ManagementRoomStartAgent agent;
  final ManagementWorkerChoice choice;
  final bool touch;
  final Future<ManagementAgentModels> Function() load;
  final ValueChanged<ManagementWorkerChoice>? onChosen;
  final Widget Function(String provider, double size)? agentIcon;

  @override
  Widget build(BuildContext context) {
    final onChosen = this.onChosen;
    return ManagementModelPill(
      key: const Key('management-worker-pill'),
      agent: agent.choosesModel
          ? managementText(context, 'Default Model')
          : managementText(context, 'Default'),
      icon: agentIcon?.call(agent.agentType, 12),
      model: choice.model,
      effort: choice.effort == null
          ? null
          : managementEffortName(choice.effort!),
      tooltip: managementText(
        context,
        'Model and thinking level for this start only',
      ),
      touch: touch,
      onPressed: onChosen == null
          ? null
          : () => unawaited(
              showManagementPopover(
                context,
                width: 320,
                builder: (_) => _WorkerPicker(
                  agent: agent,
                  choice: choice,
                  touch: touch,
                  load: load,
                  onChosen: onChosen,
                ),
              ),
            ),
    );
  }
}

class _WorkerPicker extends StatefulWidget {
  const _WorkerPicker({
    required this.agent,
    required this.choice,
    required this.touch,
    required this.load,
    required this.onChosen,
  });
  final ManagementRoomStartAgent agent;
  final ManagementWorkerChoice choice;
  final bool touch;
  final Future<ManagementAgentModels> Function() load;
  final ValueChanged<ManagementWorkerChoice> onChosen;

  @override
  State<_WorkerPicker> createState() => _WorkerPickerState();
}

class _WorkerPickerState extends State<_WorkerPicker> {
  late var _choice = widget.choice;
  ManagementAgentModels? _known;
  bool _failed = false;

  @override
  void initState() {
    super.initState();
    if (widget.agent.choosesModel) unawaited(_load());
  }

  Future<void> _load() async {
    try {
      final known = await widget.load();
      if (mounted) setState(() => _known = known);
    } catch (_) {
      if (mounted) setState(() => _failed = true);
    }
  }

  /// A model may take fewer levels than its Agent.
  List<String> _efforts(String? model) =>
      _known?.models.where((known) => known.id == model).firstOrNull?.efforts ??
      widget.agent.efforts;

  void _choose(ManagementAgentOption option, String value) {
    final chosen = value.isEmpty ? null : value;
    final model = option.isModel ? chosen : _choice.model;
    final effort = option.isModel ? _choice.effort : chosen;
    setState(
      () => _choice = (
        model: model,
        effort: _efforts(model).contains(effort) ? effort : null,
      ),
    );
    widget.onChosen(_choice);
    if (option.isModel) Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) {
    final usual = (
      value: '',
      name: managementText(context, 'Default'),
      description: '',
    );
    final model = _choice.model;
    final known = _known;
    final models = known?.models ?? const <ManagementAgentModel>[];
    final efforts = _efforts(model);
    return ManagementAgentPicker(
      agents: const [],
      agent: null,
      agentName: managementBotProviderName,
      agentTooltip: managementBotProviderName,
      options: [
        if (known != null)
          ManagementAgentOption(
            id: 'model',
            name: 'Model',
            category: 'model',
            value: model ?? '',
            choices: [
              usual,
              if (model != null && models.every((known) => known.id != model))
                (value: model, name: model, description: ''),
              for (final model in models)
                (
                  value: model.id,
                  name: model.name,
                  description: model.name == model.id ? '' : model.id,
                ),
            ],
          ),
        if (efforts.isNotEmpty)
          ManagementAgentOption(
            id: 'effort',
            name: 'Thinking Level',
            category: 'thought_level',
            value: _choice.effort ?? '',
            choices: [
              usual,
              for (final level in efforts)
                (
                  value: level,
                  name: managementEffortName(level),
                  description: '',
                ),
            ],
          ),
      ],
      takesOtherModels: known != null && !known.complete,
      unavailable: managementText(
        context,
        !widget.agent.choosesModel
            ? 'This Agent starts with its own model.'
            : _failed
            ? 'The models could not be loaded. Try again.'
            : 'Loading models…',
      ),
      touch: widget.touch,
      onAgent: null,
      onOption: _choose,
    );
  }
}
