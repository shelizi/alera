import 'package:alera_management_ui/alera_management_ui.dart'
    show ManagementSpinner;
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/anchored_card.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/quotas/application/agent_quotas.dart';
import 'package:alera_web/src/features/quotas/domain/quota_reading.dart';
import 'package:alera_web/src/features/quotas/presentation/quota_card.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The quotas in the status bar, as on the desktop: an overview, the pinned
/// accounts and a refresh. Resting the mouse on one shows its details.
class const QuotaBar({super.key, required final String runtimeId})
    extends ConsumerWidget {
  /// Below this only their number fits.
  static const _collapsedWidth = 420.0;
  static const _roomyWidth = 1000.0;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final quotas = ref.watch(agentQuotasProvider(runtimeId));
    final all = quotas.value;
    if (all == null && !quotas.isLoading && !quotas.hasError) {
      return const SizedBox.shrink();
    }
    final unpinned = ref.watch(
      workbenchLayoutControllerProvider.select(
        (layout) => layout.unpinnedQuotas,
      ),
    );
    final snapshots = all ?? const <QuotaSnapshot>[];
    final pinned = [
      for (final snapshot in snapshots)
        if (!unpinned.contains(quotaKey(snapshot))) snapshot,
    ];
    final style = Theme.of(context).textTheme.labelSmall
        ?.copyWith(color: AleraTokens.foregroundMuted);
    Widget overview(String? label) => AnchoredCard(
      onHover: true,
      card: (_) => QuotaCard(runtimeId: runtimeId),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space8),
        child: Row(
          mainAxisSize: .min,
          spacing: AleraTokens.space6,
          children: [
            const Icon(
              LucideIcons.gauge,
              size: AleraWebTokens.iconMd,
              color: AleraTokens.foregroundMuted,
            ),
            if (label != null)
              Flexible(
                child: Text(label, overflow: .ellipsis, style: style),
              ),
          ],
        ),
      ),
    );
    final refresh = quotas.isLoading
        ? const Padding(
            padding: EdgeInsets.symmetric(horizontal: AleraTokens.space8),
            // Reading the quotas takes a while. A ticker would draw the whole
            // page with each refresh of the screen for as long.
            child: ManagementSpinner(size: AleraTokens.iconSm),
          )
        : IconAction(
            tooltip: 'Refresh Quotas',
            icon: LucideIcons.refreshCw,
            size: AleraWebTokens.stripButtonSize,
            iconSize: AleraTokens.iconSm,
            onPressed: ref
                .read(agentQuotasProvider(runtimeId).notifier)
                .refresh,
          );
    final message = quotas.isLoading
        ? 'Refreshing quotas'
        : quotas.hasError
        ? 'Quota refresh failed'
        : 'No quota data';
    return LayoutBuilder(
      builder: (context, box) => box.maxWidth < _collapsedWidth
          ? Row(
              children: [
                Flexible(
                  child: overview(
                    snapshots.isEmpty
                        ? context.tr(message)
                        : context.tr('{count} agent quotas', {
                            'count': snapshots.length,
                          }),
                  ),
                ),
                refresh,
              ],
            )
          : Row(
              children: [
                overview(null),
                const _Line(),
                Flexible(
                  child: pinned.isEmpty
                      ? Padding(
                          padding: const EdgeInsets.symmetric(
                            horizontal: AleraTokens.space8,
                          ),
                          child: Tr(
                            snapshots.isEmpty ? message : 'No pinned quotas',
                            overflow: .ellipsis,
                            style: style,
                          ),
                        )
                      : SingleChildScrollView(
                          scrollDirection: .horizontal,
                          child: Row(
                            children: [
                              for (final snapshot in pinned)
                                _Summary(
                                  runtimeId: runtimeId,
                                  snapshot: snapshot,
                                  account: quotaAccountLabel(
                                    snapshot,
                                    snapshots,
                                  ),
                                  compact: box.maxWidth < _roomyWidth,
                                ),
                            ],
                          ),
                        ),
                ),
                refresh,
              ],
            ),
    );
  }
}

class const _Line() extends StatelessWidget {
  @override
  Widget build(BuildContext context) =>
      const VerticalDivider(width: 1, color: AleraTokens.borderSubtle);
}

class const _Summary({
  required final String runtimeId,
  required final QuotaSnapshot snapshot,
  required final String? account,
  required final bool compact,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final readings = quotaReadings(snapshot);
    TextStyle mono(double size, Color color) =>
        AleraTokens.monoStyle.copyWith(fontSize: size, color: color);
    final small = compact ? 8.0 : 9.0;
    return AnchoredCard(
      onHover: true,
      card: (_) => QuotaCard(runtimeId: runtimeId, only: quotaKey(snapshot)),
      child: Container(
        height: AleraWebTokens.statusBarHeight,
        padding: EdgeInsets.symmetric(
          horizontal: compact ? AleraTokens.space6 : AleraTokens.space8,
        ),
        decoration: const BoxDecoration(
          border: Border(right: BorderSide(color: AleraTokens.borderSubtle)),
        ),
        child: Row(
          spacing: compact ? AleraTokens.space4 : AleraTokens.space6,
          children: [
            QuotaIcon(
              snapshot.provider,
              size: compact ? AleraTokens.iconSm : AleraWebTokens.iconMd,
            ),
            if (account case final account?)
              Tr(account, style: mono(small, AleraTokens.foregroundMuted)),
            if (readings.isEmpty)
              Text(
                'n/a',
                style: mono(10, quotaColor(quotaLevel(snapshot, null))),
              ),
            for (final reading in readings)
              Row(
                spacing: AleraTokens.space2,
                children: [
                  Text(
                    reading.short,
                    style: mono(small, AleraTokens.foregroundFaint),
                  ),
                  Text(
                    reading.value,
                    style: mono(
                      10,
                      quotaColor(quotaLevel(snapshot, reading.remaining)),
                    ).copyWith(fontWeight: .w600),
                  ),
                ],
              ),
          ],
        ),
      ),
    );
  }
}
