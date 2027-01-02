import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/quotas/domain/quota_snapshot.dart';
import 'package:alera_mobile/src/features/quotas/presentation/agent_quota_provider_icon.dart';
import 'package:alera_mobile/src/features/quotas/presentation/quota_display_labels.dart';
import 'package:flutter/material.dart';

/// The providers that were never set up on a Host, folded into one entry. A
/// quota that fails or is used up keeps its own card.
class const UnsetQuotaProviders({
  super.key,
  required final List<QuotaSnapshot> unset,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final count = unset.map((snapshot) => snapshot.provider).toSet().length;
    return Card(
      child: ExpansionTile(
        title: Text(
          mobileText(context, 'Other providers: {count}', {'count': count}),
          style: Theme.of(context).textTheme.titleSmall,
        ),
        shape: const Border(),
        collapsedShape: const Border(),
        children: <Widget>[
          for (final snapshot in unset)
            ListTile(
              leading: AgentQuotaProviderIcon(provider: snapshot.provider),
              title: Text(
                quotaSnapshotTitle(
                  provider: snapshot.provider,
                  accountId: snapshot.accountId,
                  displayName: snapshot.displayName,
                ),
              ),
              subtitle: Text(
                normalizeQuotaText(
                  snapshot.error ?? mobileText(context, 'Not set up'),
                ),
                style: Theme.of(context).textTheme.bodySmall
                    ?.copyWith(color: AleraTokens.foregroundMuted),
              ),
            ),
        ],
      ),
    );
  }
}
