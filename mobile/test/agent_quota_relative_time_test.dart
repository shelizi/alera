import 'package:alera_mobile/src/app/localization/mobile_locale.dart';
import 'package:alera_mobile/src/features/quotas/domain/quota_snapshot.dart';
import 'package:alera_mobile/src/features/quotas/presentation/agent_quotas_view.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('quota relative time covers seconds, minutes, and hours', (
    tester,
  ) async {
    late BuildContext context;
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (value) {
            context = value;
            return const SizedBox();
          },
        ),
      ),
    );
    final now = DateTime.utc(2026, 12, 31, 12);

    expect(
      quotaRelativeTime(
        context,
        now.subtract(const Duration(seconds: 30)),
        now: now,
      ),
      '30s Ago',
    );
    expect(
      quotaRelativeTime(context, now.add(const Duration(minutes: 5)), now: now),
      '1s Ago',
    );
    expect(
      quotaRelativeTime(
        context,
        now.subtract(const Duration(minutes: 5)),
        now: now,
      ),
      '5m Ago',
    );
    expect(
      quotaRelativeTime(
        context,
        now.subtract(const Duration(hours: 2)),
        now: now,
      ),
      '2h Ago',
    );
  });

  testWidgets('stale quota uses its old read time and unread rows show none', (
    tester,
  ) async {
    late BuildContext context;
    await tester.pumpWidget(
      MaterialApp(
        locale: const Locale('zh', 'TW'),
        supportedLocales: mobileSupportedLocales,
        localizationsDelegates: GlobalMaterialLocalizations.delegates,
        home: Builder(
          builder: (value) {
            context = value;
            return const SizedBox();
          },
        ),
      ),
    );
    final now = DateTime.utc(2026, 12, 31, 12);
    final stale = QuotaSnapshot(
      provider: 'codex',
      accountId: 'default',
      displayName: 'Codex',
      status: 'stale',
      updatedAt: now.subtract(const Duration(minutes: 5)),
      error: 'Quota provider request timed out',
      windows: const <QuotaMeter>[],
      buckets: const <QuotaMeter>[],
    );
    expect(quotaUpdatedAtLabel(context, stale, now), '更新於 5 分鐘前');
    expect(
      quotaUpdatedAtLabel(
        context,
        QuotaSnapshot(
          provider: 'codex',
          accountId: 'default',
          displayName: 'Codex',
          status: 'error',
          updatedAt: now,
          error: 'No quota data',
          windows: const <QuotaMeter>[],
          buckets: const <QuotaMeter>[],
        ),
        now,
      ),
      isNull,
    );
  });
}
