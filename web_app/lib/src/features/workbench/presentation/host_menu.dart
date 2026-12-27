import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The Host in use, and a menu to switch to another one.
class const HostMenu({
  super.key,
  required final CloudRuntimeProfile host,
  required final ValueChanged<CloudRuntimeProfile> onSelected,

  /// Leaves this Host for the list of all of them.
  required final VoidCallback onManage,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final connection = ref.watch(hostConnectionProvider(host.id));
    final hosts = ref.watch(onlineHostsProvider).value ?? [host];
    return PopupMenuButton<VoidCallback>(
      tooltip: context.tr('Switch Host'),
      onOpened: () => ref.invalidate(onlineHostsProvider),
      onSelected: (run) => run(),
      itemBuilder: (_) => [
        for (final other in hosts)
          CheckedPopupMenuItem(
            value: () => onSelected(other),
            checked: other.id == host.id,
            child: Text(other.name),
          ),
        const PopupMenuDivider(height: AleraTokens.space8),
        PopupMenuItem(value: onManage, child: const Tr('My Hosts')),
      ],
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space16),
        child: Row(
          spacing: AleraTokens.space8,
          children: [
            AleraStatusDot(active: connection.hasValue && !connection.hasError),
            Expanded(
              child: Text(
                host.name,
                overflow: .ellipsis,
                style: Theme.of(context).textTheme.titleSmall,
              ),
            ),
            const Icon(
              LucideIcons.chevronsUpDown,
              size: AleraTokens.iconSm,
              color: AleraTokens.foregroundMuted,
            ),
          ],
        ),
      ),
    );
  }
}
