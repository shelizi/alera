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
  }) : remoteAgentType = null;

  /// For an Agent of another computer, of which nothing is known before [load]
  /// has asked there. A phone chooses from a panel that comes from below.
  const ManagementWorkerPill.elsewhere({
    super.key,
    required String agentType,
    required this.choice,
    required this.touch,
    required this.load,
    required this.onChosen,
    this.agentIcon,
  }) : agent = null,
       remoteAgentType = agentType;

  /// Null for an Agent of another computer.
  final ManagementRoomStartAgent? agent;
  final String? remoteAgentType;
  final ManagementWorkerChoice choice;
  final bool touch;
  final Future<ManagementAgentModels> Function() load;
  final ValueChanged<ManagementWorkerChoice>? onChosen;
  final Widget Function(String provider, double size)? agentIcon;

  @override
  Widget build(BuildContext context) {
    final onChosen = this.onChosen;
    final agent = this.agent;
    final elsewhere = agent == null;
    _WorkerPicker picker() => _WorkerPicker(
      agent: agent,
      choice: choice,
      touch: touch,
      load: load,
      onChosen: onChosen!,
    );
    return ManagementModelPill(
      key: const Key('management-worker-pill'),
      agent: managementText(
        context,
        elsewhere
            ? 'As Set There'
            : agent.choosesModel
            ? 'Default Model'
            : 'Default',
      ),
      icon: agentIcon?.call(agent?.agentType ?? remoteAgentType!, 12),
      wraps: elsewhere && touch,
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
              elsewhere && touch
                  ? _showSheet(context, picker())
                  : showManagementPopover(
                      context,
                      width: 320,
                      builder: (_) => picker(),
                    ),
            ),
    );
  }
}

Future<void> _showSheet(BuildContext context, Widget picker) {
  final locale = managementLocale(context);
  // The keyboard would leave no room for the panel.
  FocusManager.instance.primaryFocus?.unfocus();
  return showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    showDragHandle: true,
    builder: (sheet) => ManagementLocaleScope(
      locale: locale,
      child: ConstrainedBox(
        constraints: BoxConstraints(
          maxHeight: MediaQuery.sizeOf(sheet).height * 0.8,
        ),
        child: Padding(
          // Writing a model name opens the keyboard again.
          padding: EdgeInsets.only(
            bottom: MediaQuery.viewInsetsOf(sheet).bottom,
          ),
          child: SafeArea(child: picker),
        ),
      ),
    ),
  );
}

class _WorkerPicker extends StatefulWidget {
  const _WorkerPicker({
    required this.agent,
    required this.choice,
    required this.touch,
    required this.load,
    required this.onChosen,
  });
  final ManagementRoomStartAgent? agent;
  final ManagementWorkerChoice choice;
  final bool touch;
  final Future<ManagementAgentModels> Function() load;
  final ValueChanged<ManagementWorkerChoice> onChosen;

  @override
  State<_WorkerPicker> createState() => _WorkerPickerState();
}

const _noModels =
    'The other computer lists no model. The work starts as it is set there.';

class _WorkerPickerState extends State<_WorkerPicker> {
  late var _choice = widget.choice;
  ManagementAgentModels? _known;
  bool _failed = false;

  @override
  void initState() {
    super.initState();
    if (widget.agent?.choosesModel ?? true) unawaited(_load());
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
      widget.agent?.efforts ??
      _known?.efforts ??
      const [];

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
    final elsewhere = widget.agent == null;
    final choosesModel =
        widget.agent?.choosesModel ?? _known?.choosesModel ?? true;
    final usual = (
      value: '',
      name: managementText(context, elsewhere ? 'As Set There' : 'Default'),
      description: '',
    );
    final model = _choice.model;
    final known = _known;
    final models = known?.models ?? const <ManagementAgentModel>[];
    final efforts = _efforts(model);
    // A list that another computer could not read, or that is empty, is said
    // so instead of offering nothing but what is set there.
    final problem = elsewhere ? known?.problem : null;
    final listed =
        known != null &&
        (!elsewhere || choosesModel && (models.isNotEmpty || !known.complete));
    final empty = elsewhere && known != null && choosesModel && models.isEmpty;
    return ManagementAgentPicker(
      note: !listed
          ? null
          : problem == null
          ? empty
                ? managementText(context, _noModels)
                : null
          : managementText(context, problem),
      agents: const [],
      agent: null,
      agentName: managementBotProviderName,
      agentTooltip: managementBotProviderName,
      options: [
        if (listed)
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
      takesOtherModels: listed && !known.complete,
      unavailable: managementText(
        context,
        _failed
            ? 'The models could not be loaded. Try again.'
            : problem ??
                  (!choosesModel
                      ? 'This Agent starts with its own model.'
                      : empty
                      ? _noModels
                      : 'Loading models…'),
      ),
      touch: widget.touch,
      onAgent: null,
      onOption: _choose,
    );
  }
}
