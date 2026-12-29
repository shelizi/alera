import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/features/configuration_sync/domain/lead_settings_review.dart';
import 'package:alera_management_ui/alera_management_ui.dart'
    show managementBotProviderName;
import 'package:flutter/material.dart';

String leadSettingsLabel(String id) => switch (id) {
  'name' => 'Lead Name',
  'purpose' => 'Lead Instructions',
  'avatar' => 'Picture',
  'pinned' => 'Pinned',
  'agent' => 'Agent, Model And Effort',
  'asksFirst' => 'Ask Before Starting Workers',
  'undo' => 'Undo Send',
  'liveReplies' => 'Live Replies',
  'wakesADay' => 'Automatic Turns A Day',
  'automaticChecks' => 'Automatic Checks',
  _ => id,
};

String _agent(BuildContext context, LeadSettingsAgent? agent) {
  if (agent == null) return context.tr('None');
  return [
    managementBotProviderName(agent.provider),
    agent.model ?? context.tr('Default Model'),
    ?agent.effort,
  ].join(' • ');
}

/// The value as the user knows it. Long instructions are never cut.
String leadSettingsValue(
  BuildContext context,
  LeadSettingsDifference item,
  LeadSettingsSide side,
) {
  final local = side == LeadSettingsSide.local;
  if (item.id == 'agent') {
    return _agent(context, local ? item.localAgent : item.sharedAgent);
  }
  return switch (local ? item.local : item.shared) {
    null => context.tr('Automatic'),
    true => context.tr('On'),
    false => context.tr('Off'),
    '' => context.tr('Default Instructions'),
    final Map<Object?, Object?> checks => _checks(context, checks),
    final value => '$value',
  };
}

String _checks(BuildContext context, Map<Object?, Object?> checks) {
  final agents = checks['agents'];
  return [
    '${context.tr('Keep The Cache Alive')}: ${context.tr(checks['enabled'] == true ? 'On' : 'Off')}',
    context.trTemplate('Stop after {hours} hours without you', {
      'hours': '${checks['idleHours']}',
    }),
    context.trTemplate('Check silent Agents after {minutes} minutes', {
      'minutes': '${checks['silentMinutes']}',
    }),
    if (agents is Map)
      for (final MapEntry(:key, :value) in agents.entries)
        if (value is Map)
          [
            managementBotProviderName('$key'),
            if (value['enabled'] case final bool on)
              context.tr(on ? 'On' : 'Off'),
            if (value['minutes'] case final int minutes)
              context.trTemplate('{minutes} minutes', {'minutes': '$minutes'}),
          ].join(' • '),
  ].join('\n');
}

/// What the user has to know before choosing.
String? leadSettingsNote(
  BuildContext context,
  LeadSettingsDifference item,
  LeadSettingsAgent? inUse,
) {
  if (item.id == 'wakesADay' || item.id == 'automaticChecks') {
    return context.tr(
      'Each computer counts on its own, so two computers use twice as much.',
    );
  }
  if (item.id != 'agent') return null;
  final shared = item.sharedAgent;
  final now = {
    'agent': managementBotProviderName(shared?.provider),
    'model': shared?.model ?? '',
    'current': _agent(context, inUse),
  };
  return context.trTemplate(switch (shared?.readiness) {
    .agentMissing => '{agent} is not installed on this computer. The choice is kept, and the lead goes on with {current}.',
    .modelMissing => '{agent} does not offer {model} on this computer and uses its default model.',
    _ => 'Used for the next new conversation. Now in use: {current}. Change it beside Send.',
  }, now);
}
