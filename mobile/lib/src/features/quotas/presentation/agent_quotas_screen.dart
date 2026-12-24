import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';

import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/quotas/application/agent_quota_controller.dart';
import 'package:alera_mobile/src/features/quotas/presentation/agent_quotas_view.dart';
import 'package:alera_mobile/src/features/quotas/presentation/quota_settings_screen.dart';
import 'package:alera_mobile/src/features/settings/application/host_settings_controller.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

class const AgentQuotasScreen({
  super.key,
  required final PairedHostProfile host,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final quotas = ref.watch(agentQuotaControllerProvider(host.id));
    final settings = ref.watch(hostSettingsControllerProvider(host.id)).value;
    return Scaffold(
      appBar: AppBar(
        title: const MobileText('Quotas'),
        actions: <Widget>[
          IconButton(
            tooltip: mobileText(context, 'Configure Quotas'),
            onPressed: settings == null
                ? null
                : () => Navigator.of(context).push<void>(
                    MaterialPageRoute<void>(
                      builder: (_) => QuotaSettingsScreen(host: host),
                    ),
                  ),
            icon: const Icon(Icons.tune),
          ),
          IconButton(
            tooltip: mobileText(context, 'Refresh Quotas'),
            onPressed: quotas.isLoading
                ? null
                : ref
                      .read(agentQuotaControllerProvider(host.id).notifier)
                      .refresh,
            icon: const Icon(Icons.refresh),
          ),
        ],
      ),
      body: SafeArea(child: AgentQuotasView(hostId: host.id)),
    );
  }
}
