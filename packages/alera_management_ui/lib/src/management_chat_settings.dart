import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_adapter_labels.dart';
import 'management_chat_settings_controller.dart';
import 'management_localizations.dart';
import 'management_native_problem.dart';

/// The desktop settings page of one management chat panel.
class ManagementChatSettings extends StatelessWidget {
  const ManagementChatSettings({
    super.key,
    required this.controller,
    required this.adapter,
    required this.busy,
    required this.onProviderChanged,
    required this.onAdapterEdited,
    required this.onProbe,
    required this.onRefreshProbe,
    required this.onRefresh,
    required this.onSave,
  });

  final ManagementChatSettingsController controller;
  final TextEditingController adapter;
  final bool busy;

  /// Selects another default provider and copies its saved adapter path into
  /// [adapter].
  final ValueChanged<String?> onProviderChanged;

  /// The adapter path changed, so the save hint may have to appear or go away.
  final VoidCallback onAdapterEdited;
  final ValueChanged<String> onProbe;
  final VoidCallback onRefreshProbe;
  final VoidCallback onRefresh;
  final VoidCallback onSave;

  @override
  Widget build(BuildContext context) {
    final providers = controller.providers;
    final prefProvider = controller.prefProvider;
    final preferences = controller.preferences;
    final provider = providers
        .where((p) => p['provider'] == prefProvider)
        .firstOrNull;
    final probe = provider?['probe'] is Map
        ? managementJson(provider!['probe'])
        : <String, Object?>{};
    final savedPaths = preferences == null
        ? <String, Object?>{}
        : managementJson(
            managementJson(preferences['preferences'])['adapterPaths'],
          );
    final savedPath = savedPaths[prefProvider]?.toString() ?? '';
    final probeStatus = probe['status']?.toString() ?? 'notTested';
    final discovery = provider?['discovery'] is Map
        ? managementJson(provider!['discovery'])
        : <String, Object?>{};
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        DropdownButtonFormField<String>(
          key: ValueKey('management-provider-${prefProvider ?? "none"}'),
          initialValue: prefProvider,
          decoration: InputDecoration(
            labelText: managementText(context, 'Default Agent'),
            isDense: true,
          ),
          isExpanded: true,
          items: providers
              .map(
                (p) => DropdownMenuItem(
                  value: p['provider'] as String,
                  child: Text(
                    '${managementProviderName(p['provider'])}${p['available'] == true ? '' : ' (${managementText(context, ManagementNativeProblem.of(p) == null ? 'adapter not found' : 'not ready')})'}',
                  ),
                ),
              )
              .toList(),
          onChanged: busy || preferences == null ? null : onProviderChanged,
        ),
        const SizedBox(height: 8),
        TextField(
          controller: adapter,
          enabled: !busy && prefProvider != null,
          onChanged: (_) => onAdapterEdited(),
          decoration: InputDecoration(
            labelText: managementText(context, 'ACP adapter path (optional)'),
            hintText: managementText(context, 'Use installed PATH by default'),
            isDense: true,
          ),
        ),
        if (provider?['connection'] case final String connection)
          ManagementText(
            connection == 'native'
                ? 'Connected directly to the installed program.'
                : 'Connected through the ACP adapter.',
          ),
        if (provider?['connection'] == 'acp' &&
            provider?['configuredPath'] is String &&
            const {'claude', 'codex'}.contains(prefProvider))
          const ManagementText(
            'You chose this adapter. Clear its path to connect directly to the installed program.',
          ),
        if (switch (probe['signIn']) {
              'subscription' => 'Signed in with a subscription.',
              'usage' => 'Signed in with an API key, billed by usage.',
              'provider' => 'Billed by a cloud provider.',
              _ => null,
            }
            case final String signIn)
          ManagementText(signIn),
        if (ManagementNativeProblem.of(provider) case final problem?)
          ManagementNativeProblem(
            problem: problem,
            agent: managementProviderName(prefProvider),
          )
        else if (provider?['available'] == false) ...[
          ManagementText(switch (discovery['status']) {
            'cliOnly' => 'CLI found, but its separate ACP adapter is missing.',
            'configuredPathUnavailable' => 'The saved ACP adapter path is unavailable. Correct it or clear it to use PATH.',
            _ => 'ACP adapter not found. Install it separately or enter an existing adapter path.',
          }),
          if (discovery['adapterPackage'] is String)
            Text(
              managementText(
                context,
                'ACP package: {package}. Install separately, then refresh or save its absolute adapter path.',
                {'package': discovery['adapterPackage']},
              ),
            ),
        ],
        if (prefProvider == 'pi')
          const ManagementText(
            'Pi needs an explicit Pi SDK installation and the ACP adapter. Install @earendil-works/pi-coding-agent (>=1.3.0 <2) alongside @openma/pi-acp, sign in with Pi, then test the saved adapter.',
          ),
        if (provider != null && probe.isNotEmpty) ...[
          Text(
            managementText(context, 'ACP initialize: {status}', {
              'status': managementText(context, probeStatus),
            }),
          ),
          if (probe['shutdownOutcome'] is String)
            Text(
              managementText(context, 'Adapter exit: {outcome}', {
                'outcome': managementText(
                  context,
                  managementAdapterExitLabel(probe['shutdownOutcome']),
                ),
              }),
            ),
          if (probe['handshakeVerified'] == true)
            Text(
              managementText(context, 'Protocol {version} · Resume: {resume}', {
                'version': probe['protocolVersion'],
                'resume': managementText(
                  context,
                  probe['loadSession'] == true ? 'supported' : 'not advertised',
                ),
              }),
            ),
          if (probe['handshakeVerified'] == true)
            Text(
              managementText(context, 'MCP HTTP: {http} · SSE: {sse}', {
                'http': managementText(
                  context,
                  probe['mcpHttp'] == true ? 'supported' : 'not advertised',
                ),
                'sse': managementText(
                  context,
                  probe['mcpSse'] == true ? 'supported' : 'not advertised',
                ),
              }),
            ),
          if (probe['checkedAt'] is String)
            Text(
              managementText(context, 'Last checked: {time}', {
                'time': probe['checkedAt'],
              }),
            ),
          if (probe['remoteCode'] != null)
            Text(
              managementText(context, 'Adapter error code: {code}', {
                'code': probe['remoteCode'],
              }),
            ),
          const ManagementText(
            'Tests the saved adapter only. Conversation creation, login and prompt are not verified.',
          ),
          Wrap(
            children: [
              OutlinedButton(
                onPressed:
                    busy ||
                        prefProvider == null ||
                        preferences == null ||
                        adapter.text.trim() != savedPath ||
                        probeStatus == 'checking' ||
                        provider['available'] != true
                    ? null
                    : () => onProbe(prefProvider),
                child: const ManagementText('Test ACP connection'),
              ),
              TextButton(
                onPressed: busy ? null : onRefreshProbe,
                child: const ManagementText('Refresh test result'),
              ),
            ],
          ),
          if (adapter.text.trim() != savedPath)
            const ManagementText('Save adapter path before testing.'),
        ],
        SwitchListTile(
          dense: true,
          contentPadding: EdgeInsets.zero,
          title: const ManagementText('Enable management MCP'),
          subtitle: const ManagementText('Applies to newly created sessions'),
          value: controller.mcpEnabled,
          onChanged: busy ? null : (value) => controller.mcpEnabled = value,
        ),
        DropdownButtonFormField<String>(
          key: ValueKey(
            'management-mobile-access-${controller.mobileAccessLevel}',
          ),
          initialValue: controller.mobileAccessLevel,
          isExpanded: true,
          decoration: InputDecoration(
            labelText: managementText(
              context,
              'Paired mobile management access',
            ),
            isDense: true,
          ),
          items: const [
            DropdownMenuItem(
              value: 'disabled',
              child: ManagementText('Disabled'),
            ),
            DropdownMenuItem(
              value: 'readOnly',
              child: ManagementText('Read only'),
            ),
            DropdownMenuItem(
              value: 'control',
              child: ManagementText('Conversation control'),
            ),
            DropdownMenuItem(
              value: 'review',
              child: ManagementText('Control and approve actions'),
            ),
          ],
          onChanged: busy || preferences == null
              ? null
              : (value) => controller.mobileAccessLevel = value ?? 'disabled',
        ),
        const ManagementText(
          'Applies to authenticated paired or relay devices on this Host. Only the last level allows remote approval of reviewed actions and ACP permissions.',
        ),
        SwitchListTile(
          dense: true,
          contentPadding: EdgeInsets.zero,
          title: const ManagementText('Allow Agent history search'),
          subtitle: const ManagementText(
            'Index bounded previous user-message summaries locally and share matching titles and session identities with the configured management Agent.',
          ),
          value: controller.historySearchEnabled,
          onChanged: busy || preferences == null
              ? null
              : (value) => controller.historySearchEnabled = value,
        ),
        SwitchListTile(
          dense: true,
          contentPadding: EdgeInsets.zero,
          title: const ManagementText('Use Alera MCP directly'),
          subtitle: const ManagementText(
            'Automatically allow known Alera MCP tools and apply validated actions. Other tools keep their own permissions.',
          ),
          value: controller.mcpAutoApprove,
          onChanged: busy || preferences == null
              ? null
              : (value) => controller.mcpAutoApprove = value,
        ),
        Row(
          children: [
            TextButton(
              onPressed: busy ? null : onRefresh,
              child: const ManagementText('Refresh adapters'),
            ),
            const Spacer(),
            FilledButton(
              onPressed: busy || preferences == null ? null : onSave,
              child: const ManagementText('Save'),
            ),
          ],
        ),
      ],
    );
  }
}
