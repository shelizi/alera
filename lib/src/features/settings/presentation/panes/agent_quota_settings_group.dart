import 'package:alera/src/app/localization/alera_localizations.dart';

import 'dart:async';

import 'package:alera/src/app/providers.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera/src/design_system/forms/alera_checkbox.dart';
import 'package:alera/src/design_system/forms/alera_setting_row.dart';
import 'package:alera/src/design_system/forms/alera_text_field.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/design_system/layout/alera_dialog.dart';
import 'package:alera/src/design_system/layout/alera_disclosure_row.dart';
import 'package:alera/src/design_system/layout/alera_settings_group.dart';
import 'package:alera/src/features/agent_quota/domain/agent_quota.dart';
import 'package:alera/src/features/agent_quota/presentation/agent_quota_provider_icon.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/features/settings/presentation/panes/agent_quota_provider_summary.dart';
import 'package:alera/src/features/settings/presentation/rows/settings_rows.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'codex_quota_profiles_control.dart';
import 'agy_quota_profiles_control.dart';

part 'agent_quota_history_sync_group.dart';
part 'agent_quota_provider_rows.dart';
part 'agent_quota_settings_controls.dart';

class const AgentQuotaSettingsPane({
  super.key,
  required final AgentQuotaSettings settings,
  final Map<String, GlobalKey> groupKeys = const <String, GlobalKey>{},

  /// The settings search, which opens the rows it points at.
  final String query = '',
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final hostId = ref.watch(
      workbenchControllerProvider.select(
        (state) => state.activeWorkspace?.hostId ?? 'local',
      ),
    );
    final hostSettings = settings.forHost(hostId);
    final quotaState = ref.watch(agentQuotaStateProvider);
    final environment = quotaState.value?.hostId == hostId
        ? quotaState.value?.environment ?? const <String, bool>{}
        : const <String, bool>{};
    final controller = ref.read(settingsControllerProvider.notifier);
    final snapshots = quotaState.value?.hostId == hostId
        ? quotaState.value?.snapshots ?? const <AgentQuotaSnapshot>[]
        : const <AgentQuotaSnapshot>[];
    final rows = _ProviderRows(
      context: context,
      hostId: hostId,
      settings: hostSettings,
      controller: controller,
      environment: environment,
      snapshots: snapshots,
      loading: quotaState.isLoading,
      query: query,
    );

    return Column(
      crossAxisAlignment: .stretch,
      children: <Widget>[
        KeyedSubtree(
          key: groupKeys['providers'],
          child: AleraSettingsGroup(
            title: 'Provider Quotas',
            description: 'Choose which usage sources appear for the active workspace host.',
            children: <Widget>[
              AleraSettingRow(
                title: 'Active Quota Host',
                description: 'Run quota commands locally or through the installed Alera runtime for this workspace.',
                child: Align(
                  alignment: Alignment.centerRight,
                  child: Text(
                    hostId == 'local' ? 'Local' : hostId,
                    overflow: .ellipsis,
                    style: AleraTokens.monoStyle,
                  ),
                ),
              ),
              for (final provider in AgentQuotaProviderId.values)
                KeyedSubtree(
                  // The search jumps to these two by the names of the groups
                  // they used to be.
                  key: switch (provider) {
                    AgentQuotaProviderId.claude => groupKeys['claude'],
                    AgentQuotaProviderId.kimi => groupKeys['credentials'],
                    _ => null,
                  },
                  child: rows.build(provider),
                ),
              AleraDisclosureRow(
                title: 'Quota Display Order',
                summary: context.trTemplate(
                  '{count} providers enabled',
                  <String, String>{
                    'count': '${hostSettings.enabledProviders.length}',
                  },
                ),
                expand: quotaSettingsSearchMatches(
                  context,
                  query,
                  const <String>['Quota Display Order'],
                ),
                children: <Widget>[
                  AleraSettingRow(
                    title: 'Quota Display Order',
                    description: 'Set the left-to-right order of enabled providers in the status bar.',
                    controlWidth: 420,
                    child: _ProviderOrderControl(
                      providers: hostSettings.enabledProviders,
                      onChanged: (providers) {
                        unawaited(
                          controller.setAgentQuotaProviderOrder(
                            hostId: hostId,
                            providers: providers,
                          ),
                        );
                      },
                    ),
                  ),
                ],
              ),
              AleraSettingRow(
                title: 'Credential Availability',
                description: 'Check whether each configured variable exists without reading its secret value.',
                child: Align(
                  alignment: Alignment.centerRight,
                  child: TextButton.icon(
                    onPressed: quotaState.isLoading
                        ? null
                        : () {
                            ref
                                .read(agentQuotaServiceProvider)
                                .requestForceRefresh(hostId);
                            ref.invalidate(agentQuotaStateProvider);
                          },
                    icon: Icon(
                      quotaState.isLoading
                          ? AleraIcons.loading
                          : AleraIcons.refresh,
                      size: 14,
                    ),
                    label: Text(context.tr('Check Environment')),
                  ),
                ),
              ),
            ],
          ),
        ),
        const SizedBox(height: AleraTokens.space16),
        KeyedSubtree(
          key: groupKeys['historySync'],
          child: _HistorySyncGroup(
            hostId: hostId,
            settings: hostSettings,
            controller: controller,
            query: query,
          ),
        ),
      ],
    );
  }
}

void _saveEnvironment(
  SettingsController controller,
  String hostId,
  AgentQuotaEnvironmentSettings environment,
) {
  unawaited(
    controller.setAgentQuotaEnvironment(
      hostId: hostId,
      environment: environment,
    ),
  );
}

String _providerDescription(AgentQuotaProviderId provider) {
  return switch (provider) {
    AgentQuotaProviderId.claude =>
      'Read default Claude Code usage and any configured CCS profiles.',
    AgentQuotaProviderId.codex =>
      'Read Codex rate limits through the official app server.',
    AgentQuotaProviderId.kimi =>
      'Read Kimi Coding Plan usage with an API key from the host environment.',
    AgentQuotaProviderId.grok =>
      'Read Grok Build usage through its official interactive CLI.',
    AgentQuotaProviderId.cursor =>
      'Read Cursor plan usage from the local Cursor CLI session.',
    AgentQuotaProviderId.antigravity =>
      'Read Antigravity usage through the official agy CLI.',
    AgentQuotaProviderId.minimax => 'Read MiniMax Token Plan usage with an API key from the host environment.',
    AgentQuotaProviderId.zai =>
      'Read Z.ai limits with an API key from the host environment.',
    AgentQuotaProviderId.devin => "Read Devin daily and weekly quota from the host's signed-in Devin CLI session.",
    AgentQuotaProviderId.opencode => 'Estimate OpenCode Go quota and local OpenCode Zen spend from the host database.',
    AgentQuotaProviderId.vibe =>
      'Read Mistral plan usage through the installed Mistral Vibe CLI.',
  };
}
