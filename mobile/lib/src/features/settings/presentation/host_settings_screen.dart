import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/projects/presentation/projects_screen.dart';
import 'package:alera_mobile/src/features/projects/presentation/remote_directory_picker_screen.dart';
import 'package:alera_mobile/src/features/quotas/presentation/agent_quotas_screen.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_restart_result.dart';
import 'package:alera_mobile/src/features/settings/application/host_settings_controller.dart';
import 'package:alera_mobile/src/features/settings/domain/portable_host_settings.dart';
import 'package:alera_mobile/src/features/settings/presentation/host_agent_tools_section.dart';
import 'package:alera_mobile/src/features/settings/presentation/host_general_parity_tiles.dart';
import 'package:alera_mobile/src/features/settings/presentation/host_status_hooks_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

class const HostSettingsScreen({
  super.key,
  required final PairedHostProfile host,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final settings = ref.watch(hostSettingsControllerProvider(host.id));
    final settingsValue = settings.value;
    ref.listen(hostSettingsControllerProvider(host.id), (previous, next) {
      if (next.hasError && previous?.error != next.error) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: MobileText(next.error.toString())));
      }
    });
    return Scaffold(
      appBar: AppBar(title: const MobileText('Host Settings')),
      body: SafeArea(
        child: settingsValue != null
            ? _SettingsBody(host: host, settings: settingsValue)
            : settings.hasError
            ? _UnsupportedSettings(error: settings.error!)
            : const Center(child: CircularProgressIndicator()),
      ),
    );
  }
}

class const _SettingsBody({
  required final PairedHostProfile host,
  required final PortableHostSettings settings,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final controller = ref.read(
      hostSettingsControllerProvider(host.id).notifier,
    );
    final connection = ref.watch(hostConnectionControllerProvider(host.id));
    final supportsRuntimeRestart =
        connection.value?.supportsRuntimeRestart == true;
    return ListView(
      padding: AleraTokens.pagePadding,
      children: <Widget>[
        const _ScopeBanner(),
        const SizedBox(height: AleraTokens.spaceXl),
        MobileText('General', style: Theme.of(context).textTheme.titleMedium),
        const SizedBox(height: AleraTokens.spaceSm),
        Card(
          child: Column(
            children: <Widget>[
              ListTile(
                leading: const Icon(Icons.folder_outlined),
                title: const MobileText('Workspace Directory'),
                subtitle: Text(
                  settings.workspaceDirectory ??
                      mobileText(context, 'Host default'),
                  overflow: .ellipsis,
                  style: const TextStyle(
                    fontFamily: AleraTokens.monoFontFamily,
                  ),
                ),
                trailing: PopupMenuButton<String>(
                  onSelected: (value) async {
                    if (value == 'reset') {
                      await controller.updateWorkspaceDirectory(null);
                      return;
                    }
                    final path = await Navigator.of(context).push<String>(
                      MaterialPageRoute<String>(
                        builder: (_) => RemoteDirectoryPickerScreen(
                          hostId: host.id,
                          actionLabel: mobileText(context, 'Use This Folder'),
                        ),
                      ),
                    );
                    if (path != null) {
                      await controller.updateWorkspaceDirectory(path);
                    }
                  },
                  itemBuilder: (_) => const <PopupMenuEntry<String>>[
                    PopupMenuItem(
                      value: 'choose',
                      child: MobileText('Choose Folder'),
                    ),
                    PopupMenuItem(
                      value: 'reset',
                      child: MobileText('Use Host Default'),
                    ),
                  ],
                ),
              ),
              SwitchListTile(
                value: settings.confirmProjectRemoval,
                onChanged: controller.setConfirmProjectRemoval,
                title: const MobileText('Confirm Project Removal'),
                subtitle: const MobileText(
                  'Ask before removing project metadata.',
                ),
              ),
              SwitchListTile(
                value: settings.confirmWorkspaceRemoval,
                onChanged: controller.setConfirmWorkspaceRemoval,
                title: const MobileText('Confirm Workspace Removal'),
                subtitle: const MobileText(
                  'Ask before removing a managed workspace.',
                ),
              ),
              if (settings.autoArchiveWorkspacesAfterDays case final days?)
                HostAutoArchiveTile(
                  days: days,
                  enabled: connection.asData != null,
                  onChanged: (value) =>
                      controller.setAutoArchiveWorkspacesAfterDays(
                        value,
                        expectedRevision: settings.revision,
                      ),
                ),
              if (settings.supportsDefaultAgentProfile)
                HostDefaultAgentProfileTile(
                  profileId: settings.defaultAgentProfileId,
                  enabled: connection.asData != null,
                  loadProfiles: () async {
                    final client = await ref.read(
                      hostConnectionControllerProvider(host.id).future,
                    );
                    return client.listAgentProfiles();
                  },
                  onChanged: (value) => controller.setDefaultAgentProfile(
                    value,
                    expectedRevision: settings.revision,
                  ),
                ),
            ],
          ),
        ),
        const SizedBox(height: AleraTokens.spaceXl),
        if (supportsRuntimeRestart) ...<Widget>[
          MobileText('Runtime', style: Theme.of(context).textTheme.titleMedium),
          const SizedBox(height: AleraTokens.spaceSm),
          Card(
            child: ListTile(
              leading: const Icon(Icons.restart_alt),
              title: const MobileText('Restart Runtime'),
              subtitle: const MobileText(
                'Restart the runtime host and reconnect this app.',
              ),
              onTap: () => _restartRuntime(context, ref, host.id),
            ),
          ),
          const SizedBox(height: AleraTokens.spaceXl),
        ],
        MobileText('Manage', style: Theme.of(context).textTheme.titleMedium),
        const SizedBox(height: AleraTokens.spaceSm),
        Card(
          child: Column(
            children: <Widget>[
              _NavigationTile(
                icon: Icons.account_tree_outlined,
                title: 'Projects',
                scope: 'On this host',
                onTap: () => Navigator.of(context).push<void>(
                  MaterialPageRoute<void>(
                    builder: (_) => ProjectsScreen(host: host),
                  ),
                ),
              ),
              _NavigationTile(
                icon: Icons.speed_outlined,
                title: 'Quotas',
                scope: 'On this host',
                onTap: () => Navigator.of(context).push<void>(
                  MaterialPageRoute<void>(
                    builder: (_) => AgentQuotasScreen(host: host),
                  ),
                ),
              ),
            ],
          ),
        ),
        const SizedBox(height: AleraTokens.spaceXl),
        HostAgentToolsSection(hostId: host.id),
        const SizedBox(height: AleraTokens.spaceXl),
        HostStatusHooksTile(hostId: host.id, hooks: settings.agentStatusHooks),
        if (connection.value case final client?)
          ManagementReportDelaySettings(
            key: ObjectKey(client),
            client: ManagementAgentClient.mobile(
              (type, payload, timeout) =>
                  client.request(type, payload, timeout),
            ),
            frame: (context, controls) => Column(
              crossAxisAlignment: .stretch,
              children: <Widget>[
                const SizedBox(height: AleraTokens.spaceXl),
                Text(
                  managementText(context, 'Group Chat'),
                  style: Theme.of(context).textTheme.titleMedium,
                ),
                const SizedBox(height: AleraTokens.spaceSm),
                Card(
                  child: Padding(
                    padding: AleraTokens.contentPadding,
                    child: controls,
                  ),
                ),
              ],
            ),
          ),
      ],
    );
  }
}

Future<void> _restartRuntime(
  BuildContext context,
  WidgetRef ref,
  String hostId,
) async {
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (context) => AleraConfirmDialog(
      title: mobileText(context, 'Restart Runtime?'),
      message: mobileText(
        context,
        'Restarting disconnects every client. Active terminals, agents, and background jobs must stop first.',
      ),
      confirmLabel: mobileText(context, 'Restart Runtime'),
      cancelLabel: mobileText(context, 'Cancel'),
    ),
  );
  if (confirmed != true || !context.mounted) {
    return;
  }

  final controller = ref.read(
    hostConnectionControllerProvider(hostId).notifier,
  );
  try {
    await controller.restartRuntime();
  } on RuntimeRestartBusyException catch (busy) {
    if (!context.mounted) {
      return;
    }
    final force = await showDialog<bool>(
      context: context,
      builder: (context) => AleraConfirmDialog(
        title: mobileText(context, 'Force Restart Runtime?'),
        message: busy.confirmationMessage,
        confirmLabel: mobileText(context, 'Force Restart'),
        cancelLabel: mobileText(context, 'Cancel'),
        destructive: true,
      ),
    );
    if (force != true) {
      return;
    }
    try {
      await controller.restartRuntime(force: true);
    } on Object {
      if (context.mounted) {
        _showRestartFailure(context);
      }
      return;
    }
  } on Object {
    if (context.mounted) {
      _showRestartFailure(context);
    }
    return;
  }
  if (context.mounted) {
    ScaffoldMessenger.of(
      context,
    ).showSnackBar(const SnackBar(content: MobileText('Runtime restarting')));
  }
}

void _showRestartFailure(BuildContext context) {
  ScaffoldMessenger.of(context).showSnackBar(
    const SnackBar(content: MobileText('Could not restart runtime')),
  );
}

class const _ScopeBanner() extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return DecoratedBox(
      decoration: BoxDecoration(
        color: AleraTokens.surfaceVariant,
        borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
        border: Border.all(color: AleraTokens.border),
      ),
      child: const Padding(
        padding: AleraTokens.contentPadding,
        child: Row(
          children: <Widget>[
            Icon(Icons.sync_outlined, color: AleraTokens.info),
            SizedBox(width: AleraTokens.spaceMd),
            Expanded(
              child: MobileText(
                'Host settings sync live with every connected Alera client.',
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class const _NavigationTile({
  required final IconData icon,
  required final String title,
  required final String scope,
  required final VoidCallback onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return ListTile(
      leading: Icon(icon),
      title: MobileText(title),
      subtitle: MobileText(scope),
      trailing: const Icon(Icons.chevron_right),
      onTap: onTap,
    );
  }
}

class const _UnsupportedSettings({required final Object error})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Center(
      child: Padding(
        padding: AleraTokens.contentPadding,
        child: MobileText(error.toString(), textAlign: .center),
      ),
    );
  }
}
