import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/features/agent_quota/domain/agent_quota.dart';
import 'package:alera/src/features/settings/presentation/panes/agent_quota_provider_summary.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  const words = AleraLocalizations(Locale('en'));

  AgentQuotaSnapshot snapshot({
    String status = 'ok',
    String? error,
    double? usedPercent,
    bool notSetUp = false,
  }) => AgentQuotaSnapshot.fromJson(<String, Object?>{
    'provider': 'devin',
    'status': status,
    'error': error,
    'notSetUp': notSetUp,
    'windows': <Object?>[
      if (usedPercent != null)
        <String, Object?>{'label': 'Weekly', 'usedPercent': usedPercent},
    ],
  });

  QuotaProviderSummary summary(
    List<AgentQuotaSnapshot> snapshots, {
    bool enabled = true,
  }) => quotaProviderSummary(
    words: words,
    enabled: enabled,
    loading: false,
    accounts: 1,
    snapshots: snapshots,
  );

  test('a used up or failed quota is named on the closed row', () {
    final usedUp = summary(<AgentQuotaSnapshot>[snapshot(usedPercent: 100)]);
    expect(usedUp.text, '1 account · Used up');
    expect(usedUp.needsAttention, isTrue);

    final failed = summary(<AgentQuotaSnapshot>[
      snapshot(status: 'unavailable', error: 'Sign in with Devin again.'),
    ]);
    expect(failed.text, '1 account · Sign in with Devin again.');
    expect(failed.needsAttention, isTrue);
  });

  test('a provider that was never set up asks for nothing', () {
    final never = summary(<AgentQuotaSnapshot>[
      snapshot(status: 'unavailable', error: 'Sign in.', notSetUp: true),
    ]);
    expect(never.text, '1 account · Not set up');
    expect(never.needsAttention, isFalse);

    final off = summary(<AgentQuotaSnapshot>[
      snapshot(usedPercent: 100),
    ], enabled: false);
    expect(off.text, '1 account · Off');
    expect(off.needsAttention, isFalse);
  });
}
