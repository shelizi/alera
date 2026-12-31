import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/quotas/presentation/quota_card.dart';
import 'package:alera_web/src/features/quotas/presentation/quota_refresh_button.dart';
import 'package:flutter/material.dart';

/// What is left of the plans of the Agents, as a page of its own on a phone. A
/// wide window has it in the status bar.
class const QuotasPage({super.key, required final String runtimeId})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Material(
    color: AleraTokens.surface,
    child: Column(
      crossAxisAlignment: .stretch,
      children: [
        Container(
          height: AleraWebTokens.headerHeight,
          color: AleraTokens.surfaceVariant,
          padding: const EdgeInsets.only(left: AleraTokens.space16),
          child: Row(
            children: [
              Expanded(
                child: Tr(
                  'Quotas',
                  style: Theme.of(context).textTheme.titleSmall,
                ),
              ),
              QuotaRefreshButton(
                runtimeId: runtimeId,
                size: AleraWebTokens.phoneButtonSize,
                iconSize: AleraTokens.space16,
              ),
            ],
          ),
        ),
        const Divider(height: 1, color: AleraTokens.borderSubtle),
        Expanded(child: QuotaList(runtimeId: runtimeId, page: true)),
      ],
    ),
  );
}
