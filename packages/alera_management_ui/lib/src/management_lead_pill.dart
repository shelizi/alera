import 'dart:async';

import 'package:flutter/material.dart';

import 'management_agent_options.dart';
import 'management_agent_picker.dart';
import 'management_bot_labels.dart';
import 'management_lead_models.dart';
import 'management_lead_settings.dart';
import 'management_localizations.dart';
import 'management_rooms_controller.dart';

typedef _AgentIcon = Widget Function(String provider, double size);

/// Who answers as the lead, and with which model. It changes both like the
/// same button of an ordinary chat.
class ManagementLeadPill extends StatelessWidget {
  const ManagementLeadPill({
    super.key,
    required this.rooms,
    required this.touch,
    required this.enabled,
    this.agentIcon,
  });
  final ManagementRoomsController rooms;
  final bool touch;
  final bool enabled;
  final _AgentIcon? agentIcon;

  @override
  Widget build(BuildContext context) {
    final lead = rooms.lead;
    final next = rooms.leadGoesTo;
    final provider = next ?? lead?.provider;
    final agent = provider == null
        ? managementText(context, 'Agent')
        : managementBotProviderName(provider);
    return ManagementModelPill(
      key: const Key('management-lead-pill'),
      agent: agent,
      icon: provider == null ? null : agentIcon?.call(provider, 12),
      model: next != null
          ? null
          : lead?.signedOut ?? false
          ? managementText(context, 'Not Signed In')
          : lead?.modelName,
      effort: next == null ? lead?.effortName : null,
      tooltip: managementText(context, 'Agent: {agent}', {'agent': agent}),
      touch: touch,
      onPressed: !enabled || next != null
          ? null
          : () => unawaited(
              showManagementPopover(
                context,
                width: 340,
                builder: (_) => _LeadPicker(
                  rooms: rooms,
                  touch: touch,
                  agentIcon: agentIcon,
                ),
              ),
            ),
    );
  }
}

class _LeadPicker extends StatefulWidget {
  const _LeadPicker({
    required this.rooms,
    required this.touch,
    required this.agentIcon,
  });
  final ManagementRoomsController rooms;
  final bool touch;
  final _AgentIcon? agentIcon;

  @override
  State<_LeadPicker> createState() => _LeadPickerState();
}

class _LeadPickerState extends State<_LeadPicker> {
  late final _models = ManagementLeadModels(widget.rooms);
  List<String>? _agents;
  String? _shown;
  (String?, String?)? _chosen;

  @override
  void initState() {
    super.initState();
    widget.rooms.addListener(_follow);
    _follow();
    unawaited(_loadAgents());
  }

  @override
  void dispose() {
    widget.rooms.removeListener(_follow);
    _models.dispose();
    super.dispose();
  }

  Future<void> _loadAgents() async {
    final agents = await widget.rooms.leadAgents();
    if (mounted) setState(() => _agents = agents);
  }

  /// Another app may change the Agent or the model while this is open.
  void _follow() {
    final lead = widget.rooms.lead;
    if (lead == null || lead.archived || !lead.choosesModel) {
      return;
    }
    final chosen = (lead.modelName, lead.effortName ?? '${lead.signedOut}');
    if (lead.provider != _shown) {
      _shown = lead.provider;
      unawaited(_models.show());
    } else if (chosen != _chosen) {
      unawaited(_models.refresh());
    }
    _chosen = chosen;
  }

  void _choose(ManagementAgentOption option, String value) {
    if (!option.isModel) {
      unawaited(_models.choose(option, value));
      return;
    }
    Navigator.pop(context);
    unawaited(widget.rooms.setLeadOption(option.id, value));
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([widget.rooms, _models]),
    builder: (context, _) {
      // An archived one comes back with any Agent, also its own.
      final known = widget.rooms.lead;
      final lead = known?.archived ?? true ? null : known;
      return ManagementAgentPicker(
        agents: _agents,
        agent: lead?.provider,
        icon: widget.agentIcon,
        agentName: managementBotProviderName,
        agentTooltip: (agent) => [
          managementBotProviderName(agent),
          managementText(context, managementLeadAgentNote(agent)),
        ].join(' · '),
        options: _models.options,
        unavailable: managementText(
          context,
          lead == null
              ? 'Choose an Agent for the lead.'
              : lead.choosesModel
              ? _models.problem
              : 'Model: no options reported',
          {'agent': managementBotProviderName(lead?.provider ?? '')},
        ),
        touch: widget.touch,
        onAgent: (agent) {
          if (agent == lead?.provider) return;
          final defaults = managementLeadDefaults(context);
          Navigator.pop(context);
          unawaited(widget.rooms.switchLead(agent, defaults));
        },
        onOption: lead == null || _models.choosing ? null : _choose,
      );
    },
  );
}
