import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/settings/application/host_settings_controller.dart';
import 'package:alera_mobile/src/features/settings/domain/portable_host_settings.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// The one row of the Host settings that stands for all status hooks.
class const HostStatusHooksTile({
  super.key,
  required final String hostId,
  required final Map<String, bool> hooks,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final on = supportedAgentHooks
        .where((agent) => hooks[agent] == true)
        .length;
    return Card(
      child: ListTile(
        leading: const Icon(Icons.sensors_outlined),
        title: Text(
          mobileText(context, 'Status Hooks ({on}/{total} On)', {
            'on': '$on',
            'total': '${supportedAgentHooks.length}',
          }),
        ),
        trailing: const Icon(Icons.chevron_right),
        onTap: () => Navigator.of(context).push<void>(
          MaterialPageRoute<void>(
            builder: (_) => HostStatusHooksScreen(hostId: hostId),
          ),
        ),
      ),
    );
  }
}

class const HostStatusHooksScreen({super.key, required final String hostId})
    extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final settings = ref.watch(hostSettingsControllerProvider(hostId)).value;
    final controller = ref.read(
      hostSettingsControllerProvider(hostId).notifier,
    );
    return Scaffold(
      appBar: AppBar(title: const MobileText('Status Hooks')),
      body: SafeArea(
        child: settings == null
            ? const Center(child: CircularProgressIndicator())
            : ListView(
                padding: AleraTokens.pagePadding,
                children: <Widget>[
                  const MobileText('Report direct terminal agent status.'),
                  const SizedBox(height: AleraTokens.spaceSm),
                  Card(
                    child: Column(
                      children: <Widget>[
                        for (final agent in supportedAgentHooks)
                          SwitchListTile(
                            value: settings.agentStatusHooks[agent] == true,
                            onChanged: (value) =>
                                controller.setAgentHook(agent, value),
                            title: Text(
                              agent == 'fx'
                                  ? mobileText(context, 'fx Status')
                                  : mobileText(context, '{agent} Hooks', {
                                      'agent': agentHookLabels[agent],
                                    }),
                            ),
                            // Only fx works differently from the rest.
                            subtitle: agent == 'fx'
                                ? const MobileText(
                                    'Report status through the built-in Herdr integration on macOS and Linux.',
                                  )
                                : null,
                          ),
                      ],
                    ),
                  ),
                ],
              ),
      ),
    );
  }
}
