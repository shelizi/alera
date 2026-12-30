import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_adapter_labels.dart';
import 'management_agent_options.dart';
import 'management_agent_picker.dart';
import 'management_localizations.dart';

bool canChangeManagementAgent({
  required bool fresh,
  required bool canControl,
  required bool busy,
  required bool hasPendingCreate,
  required bool single,
  required String? turn,
}) =>
    fresh &&
    canControl &&
    !busy &&
    !hasPendingCreate &&
    !(single && turn != null);

void Function(ManagementAgentOption, String)? buildManagementOptionSetter({
  required ManagementScope? scope,
  required bool fresh,
  required bool canControl,
  required bool busy,
  required bool configPending,
  required bool archived,
  required String phase,
  required bool Function() isStillReady,
  required Future<void> Function(Future<void> Function() action) run,
  required ManagementAgentClient Function() client,
}) {
  if (!fresh ||
      !canControl ||
      busy ||
      configPending ||
      archived ||
      phase != 'ready' ||
      scope == null) {
    return null;
  }
  return (option, value) {
    if (!isStillReady() || value == option.value) return;
    unawaited(
      run(() async {
        final reply = await client().setConfigOption(scope, option.id, value);
        if (reply['accepted'] != true) {
          throw const FormatException('Configuration change not admitted');
        }
      }),
    );
  };
}

String managementModelUnavailableLabel(
  BuildContext context, {
  required bool active,
  required bool fresh,
  required String phase,
}) => managementText(
  context,
  !active && fresh
      ? 'Model: loads when you write'
      : fresh && phase == 'ready'
      ? 'Model: no options reported'
      : 'Model: waiting for Agent',
);

Future<void> showManagementAgentPicker({
  required BuildContext context,
  required BuildContext anchor,
  required bool archived,
  required String? sessionId,
  required ValueNotifier<int> pickerChanges,
  required bool Function() agentsLoaded,
  required List<ManagementJson> Function() providers,
  required ManagementJson? Function() record,
  required ManagementJson Function() status,
  required String? Function() currentSessionId,
  required bool mobile,
  required bool single,
  required bool touch,
  required bool canControl,
  required bool Function() canChangeAgent,
  required void Function(ManagementAgentOption, String)? Function(bool archived)
  optionSetter,
  required String Function() unavailable,
  required Widget Function(String provider, double size)? agentIcon,
  required void Function(bool open) setOpen,
  required Future<void> Function() loadAgents,
  required void Function(String agent, String? current) onSelectAgent,
}) async {
  setOpen(true);
  if (canControl) unawaited(loadAgents());
  await showManagementPopover(
    anchor,
    width: 340,
    builder: (popover) => ValueListenableBuilder(
      valueListenable: pickerChanges,
      builder: (_, _, _) {
        final current = record()?['provider'] as String?;
        final setOption = optionSetter(archived);
        void close() {
          final route = ModalRoute.of(popover);
          if (route?.isCurrent == true) Navigator.of(popover).pop();
        }

        return ManagementAgentPicker(
          agents: !agentsLoaded()
              ? null
              : {
                  for (final item in providers())
                    if (mobile || item['available'] == true)
                      if (item['provider'] case final String provider) provider,
                  ?current,
                }.toList(),
          agent: current,
          icon: agentIcon,
          agentName: managementProviderName,
          agentTooltip: (agent) => single || agent == current
              ? managementProviderName(agent)
              : managementText(context, 'New session with {agent}', {
                  'agent': managementProviderName(agent),
                }),
          options: ManagementAgentOption.listFrom(status()['configOptions']),
          unavailable: unavailable(),
          touch: touch,
          onAgent: !canChangeAgent() || currentSessionId() != sessionId
              ? null
              : (agent) {
                  if (agent == current) return;
                  close();
                  onSelectAgent(agent, current);
                },
          onOption: setOption == null || currentSessionId() != sessionId
              ? null
              : (option, value) {
                  if (option.isModel) close();
                  setOption(option, value);
                },
        );
      },
    ),
  );
  setOpen(false);
}
