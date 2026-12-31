import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/anchored_card.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/hosts/domain/host_labels.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The Host status in the bottom-left bar, opening an upward menu to switch
/// Hosts or manage all of them.
class const HostMenu({
  super.key,
  required final CloudRuntimeProfile host,
  required final ValueChanged<CloudRuntimeProfile> onSelected,

  /// Leaves this Host for the list of all of them.
  required final VoidCallback onManage,
  final double maxWidth = 200,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<HostMenu> createState() => _HostMenuState();
}

class _HostMenuState extends ConsumerState<HostMenu> {
  final _card = AnchoredCardController();

  void _pick(VoidCallback action) {
    _card.hide();
    action();
  }

  @override
  Widget build(BuildContext context) {
    final host = widget.host;
    final connection = ref.watch(hostConnectionProvider(host.id));
    final connected = connection.hasValue && !connection.hasError;
    final hosts = ref.watch(onlineHostsProvider).value ?? [host];
    final labels = hostLabels([
      for (final one in {host, ...hosts}) (id: one.id, name: one.name),
    ]);
    final name = labels[host.id]!;
    final status = context.tr(
      connection.isLoading
          ? 'Connecting to {host}'
          : connected
          ? 'Connected to {host}'
          : 'Disconnected from {host}',
      {'host': name},
    );
    final steady = connected && !connection.isLoading;
    return ConstrainedBox(
      constraints: BoxConstraints(maxWidth: widget.maxWidth),
      child: AnchoredCard(
        key: const ValueKey('host-menu-trigger'),
        controller: _card,
        onOpened: () => ref.invalidate(onlineHostsProvider),
        card: (_) => ConstrainedBox(
          key: const ValueKey('host-menu-popup'),
          constraints: const BoxConstraints(
            minWidth: AleraWebTokens.contextMenuWidth,
            maxWidth: AleraWebTokens.sidebarDefaultWidth,
          ),
          child: Padding(
            padding: const EdgeInsets.symmetric(vertical: AleraTokens.space4),
            child: SingleChildScrollView(
              child: Column(
                mainAxisSize: .min,
                crossAxisAlignment: .stretch,
                children: [
                  for (final other in hosts)
                    _HostMenuRow(
                      key: ValueKey('host-menu-item-${other.id}'),
                      label: labels[other.id]!,
                      checked: other.id == host.id,
                      onTap: () => _pick(() => widget.onSelected(other)),
                    ),
                  const Divider(height: AleraTokens.space8),
                  _HostMenuRow(
                    key: const ValueKey('host-menu-manage'),
                    label: context.tr('My Hosts'),
                    icon: LucideIcons.monitor,
                    onTap: () => _pick(widget.onManage),
                  ),
                ],
              ),
            ),
          ),
        ),
        child: Semantics(
          button: true,
          label: context.tr('Switch Host'),
          child: Tooltip(
            message: status,
            child: SizedBox(
              height: double.infinity,
              child: Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: AleraTokens.space12,
                ),
                child: Row(
                  mainAxisSize: .min,
                  spacing: AleraTokens.space8,
                  children: [
                    AleraStatusDot(active: connected),
                    Flexible(
                      child: Text(
                        steady ? name : status,
                        overflow: .ellipsis,
                        style: Theme.of(context).textTheme.labelSmall
                            ?.copyWith(color: AleraTokens.foregroundMuted),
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
            ),
          ),
        ),
      ),
    );
  }
}

class const _HostMenuRow({
  super.key,
  required final String label,
  required final VoidCallback onTap,
  final bool checked = false,
  final IconData? icon,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => InkWell(
    onTap: onTap,
    child: Container(
      height: AleraWebTokens.menuRowHeight,
      padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space12),
      child: Row(
        spacing: AleraTokens.space8,
        children: [
          if (icon != null)
            Icon(
              icon,
              size: AleraTokens.iconSm,
              color: AleraTokens.foregroundMuted,
            )
          else if (checked)
            const Icon(
              LucideIcons.check,
              size: AleraTokens.iconSm,
              color: AleraTokens.foreground,
            )
          else
            const SizedBox.square(dimension: AleraTokens.iconSm),
          Expanded(
            child: Text(
              label,
              overflow: .ellipsis,
              style: Theme.of(context).textTheme.bodySmall,
            ),
          ),
        ],
      ),
    ),
  );
}
