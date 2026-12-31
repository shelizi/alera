import 'package:alera_management_ui/alera_management_ui.dart'
    show ManagementSpinner;
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/quotas/application/agent_quotas.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Asks for all quotas again, and shows while that takes place.
class const QuotaRefreshButton({
  super.key,
  required final String runtimeId,
  final double size = AleraWebTokens.stripButtonSize,
  final double iconSize = AleraTokens.iconSm,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) =>
      ref.watch(agentQuotasProvider(runtimeId)).isLoading
      ? SizedBox(
          width: size,
          // Reading the quotas takes a while. A ticker would draw the whole
          // page with each refresh of the screen for as long.
          child: Center(child: ManagementSpinner(size: iconSize)),
        )
      : IconAction(
          tooltip: 'Refresh Quotas',
          icon: LucideIcons.refreshCw,
          size: size,
          iconSize: iconSize,
          onPressed: ref.read(agentQuotasProvider(runtimeId).notifier).refresh,
        );
}
