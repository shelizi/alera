import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/features/agent_quota/domain/agent_quota.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:flutter/widgets.dart';

/// The line of a closed provider row. [needsAttention] marks what the user has
/// to act on, which must be readable without opening the row.
typedef QuotaProviderSummary = ({String text, bool needsAttention});

int quotaProviderAccountCount(
  AgentQuotaHostSettings settings,
  AgentQuotaProviderId provider,
) => switch (provider) {
  AgentQuotaProviderId.claude =>
    (settings.claudeDefaultEnabled ? 1 : 0) + settings.claudeProfiles.length,
  AgentQuotaProviderId.codex => 1 + settings.codexProfiles.length,
  AgentQuotaProviderId.agy => 1 + settings.agyProfiles.length,
  _ => 1,
};

String quotaCredentialLabel(bool? present) => switch (present) {
  true => 'Set',
  false => 'Not set',
  null => 'Not checked',
};

QuotaProviderSummary quotaProviderSummary({
  required AleraLocalizations words,
  required bool enabled,
  required bool loading,
  required int accounts,
  required List<AgentQuotaSnapshot> snapshots,
  bool needsCredential = false,
  bool? credential,
}) {
  final parts = <String>[
    accounts == 1
        ? words.translate('1 account')
        : words.translateTemplate('{count} accounts', <String, String>{
            'count': '$accounts',
          }),
    if (needsCredential)
      words.translate(switch (credential) {
        true => 'Credential set',
        false => 'Credential not set',
        null => 'Credential not checked',
      }),
  ];
  if (!enabled) {
    return (
      text: <String>[...parts, words.translate('Off')].join(' · '),
      needsAttention: false,
    );
  }
  final problems = <String>[];
  for (final snapshot in snapshots) {
    if (snapshot.notSetUp && !snapshot.hasUsage) continue;
    final String problem;
    if (snapshot.status != AgentQuotaStatus.ok) {
      problem =
          snapshot.error ?? words.translate('The quota could not be read');
    } else if ((snapshot.remainingPercent ?? 100) <= 0) {
      problem = words.translate('Used up');
    } else {
      continue;
    }
    problems.add(
      snapshots.length > 1 ? '${snapshot.displayName}: $problem' : problem,
    );
  }
  final state = problems.isNotEmpty
      ? problems.join('; ')
      : words.translate(
          snapshots.isEmpty
              ? (loading ? 'Checking' : 'Not checked')
              : snapshots.every(
                  (snapshot) => snapshot.notSetUp && !snapshot.hasUsage,
                )
              ? 'Not set up'
              : 'OK',
        );
  return (
    text: <String>[...parts, state].join(' · '),
    needsAttention: problems.isNotEmpty,
  );
}

/// Whether the settings search points at one of [terms], in English or in the
/// language on screen.
bool quotaSettingsSearchMatches(
  BuildContext context,
  String query,
  List<String> terms,
) {
  final needle = query.trim().toLowerCase();
  // Every row is about quotas, so that word alone opens nothing.
  if (needle.length < 3 || 'quotas'.contains(needle)) return false;
  return terms.any(
    (term) =>
        term.toLowerCase().contains(needle) ||
        context.tr(term).toLowerCase().contains(needle),
  );
}
