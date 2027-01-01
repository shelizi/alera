import 'dart:async';

import 'package:alera_management_ui/alera_management_ui.dart'
    show ManagementSpinner;
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/quotas/application/agent_quotas.dart';
import 'package:alera_web/src/features/quotas/presentation/quota_bar.dart';
import 'package:alera_web/src/features/quotas/presentation/quota_card.dart';
import 'package:alera_web/src/features/quotas/presentation/quotas_page.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_layout.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

class _Reading extends AgentQuotas {
  @override
  Future<List<QuotaSnapshot>?> build(String runtimeId) =>
      Completer<Never>().future;
}

class _Layouts implements WorkbenchLayoutStore {
  @override
  String? read() => null;
  @override
  void write(String layout) {}
}

void main() {
  testWidgets('reading the quotas draws a few frames a second', (tester) async {
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          agentQuotasProvider('host').overrideWith(_Reading.new),
          workbenchLayoutStoreProvider.overrideWithValue(_Layouts()),
        ],
        child: const MaterialApp(
          home: Scaffold(body: QuotaBar(runtimeId: 'host')),
        ),
      ),
    );
    await tester.pump(const Duration(seconds: 1));
    expect(find.byType(ManagementSpinner), findsOneWidget);
    // A ticker asks for the next frame at once, this waits for its timer.
    expect(tester.binding.hasScheduledFrame, isFalse);
    var frames = 0;
    for (var i = 0; i < 100; i++) {
      await tester.pump(const Duration(milliseconds: 10));
      if (tester.binding.hasScheduledFrame) frames++;
    }
    expect(frames, lessThanOrEqualTo(6));
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('the page lists every account without the pins of the card', (
    tester,
  ) async {
    final accounts = [
      for (final provider in ['claude', 'codex'])
        QuotaSnapshot.fromJson({
          'provider': provider,
          'accountId': 'default',
          'displayName': '',
          'status': 'ok',
          'updatedAt': 0,
          'windows': [
            {
              'label': 'Weekly',
              'name': 'Weekly',
              'usedPercent': 25.0,
              'remainingPercent': 75.0,
            },
          ],
          'buckets': <Object?>[],
          'amounts': <Object?>[],
        }),
    ];
    for (final (page, pins) in [
      (const QuotasPage(runtimeId: 'host'), findsNothing),
      (const QuotaCard(runtimeId: 'host'), findsNWidgets(2)),
    ]) {
      await tester.pumpWidget(
        ProviderScope(
          key: UniqueKey(),
          overrides: [
            agentQuotasProvider.overrideWithBuild((_, _) async => accounts),
            workbenchLayoutStoreProvider.overrideWithValue(_Layouts()),
          ],
          child: MaterialApp(home: Scaffold(body: page)),
        ),
      );
      await tester.pump();
      await tester.pump();
      expect(find.byType(LinearProgressIndicator), findsNWidgets(2));
      expect(find.byTooltip('Refresh'), findsNWidgets(2));
      expect(find.byTooltip('Remove From Status Bar'), pins);
    }
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('quota card shows and advances the provider reading time', (
    tester,
  ) async {
    final now = DateTime.now().toUtc();
    final snapshot = QuotaSnapshot.fromJson({
      'provider': 'codex',
      'accountId': 'default',
      'displayName': 'Codex',
      'status': 'ok',
      'updatedAt': now
          .subtract(const Duration(seconds: 30))
          .millisecondsSinceEpoch,
      'windows': <Object?>[],
      'buckets': <Object?>[],
      'amounts': <Object?>[],
    });
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          agentQuotasProvider.overrideWithBuild((_, _) async => [snapshot]),
          workbenchLayoutStoreProvider.overrideWithValue(_Layouts()),
        ],
        child: const MaterialApp(
          home: Scaffold(body: QuotaCard(runtimeId: 'host')),
        ),
      ),
    );
    await tester.pump();
    await tester.pump();

    expect(find.text('Updated 30 seconds ago'), findsOneWidget);
    // The age is read from the wall clock, which a pump alone does not move.
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(seconds: 1)),
    );
    await tester.pump(const Duration(seconds: 1));
    expect(find.text('Updated 31 seconds ago'), findsOneWidget);

    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('an account name is not translated', (tester) async {
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          agentQuotasProvider.overrideWithBuild(
            (_, _) async => [
              QuotaSnapshot.fromJson({
                'provider': 'opencode',
                'accountId': 'go',
                'displayName': 'OpenCode',
                'status': 'unavailable',
                'updatedAt': 0,
                'windows': <Object?>[],
                'buckets': <Object?>[],
                'amounts': <Object?>[],
              }),
            ],
          ),
          workbenchLayoutStoreProvider.overrideWithValue(_Layouts()),
        ],
        child: const MaterialApp(
          locale: Locale.fromSubtags(
            languageCode: 'zh',
            scriptCode: 'Hant',
            countryCode: 'TW',
          ),
          supportedLocales: [
            Locale.fromSubtags(
              languageCode: 'zh',
              scriptCode: 'Hant',
              countryCode: 'TW',
            ),
          ],
          localizationsDelegates: GlobalMaterialLocalizations.delegates,
          home: Scaffold(body: QuotaCard(runtimeId: 'host')),
        ),
      ),
    );
    await tester.pump();
    await tester.pump();
    expect(find.textContaining(' - Go'), findsOneWidget);
    expect(find.textContaining('前往'), findsNothing);
    await tester.pumpWidget(const SizedBox());
  });
}
