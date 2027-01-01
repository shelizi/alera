import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/features/agent_quota/domain/agent_quota.dart';
import 'package:alera/src/features/agent_quota/domain/agent_quota_forecast.dart';
import 'package:alera/src/features/agent_quota/presentation/agent_quota_forecast_chart.dart';
import 'package:alera/src/features/agent_quota/presentation/agent_quota_forecast_section.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_test/flutter_test.dart';

/// A time still to come, so that it is shown.
final int _soon = DateTime.now().millisecondsSinceEpoch + 3600000;

void main() {
  testWidgets('says each of the conclusions', (tester) async {
    await _pump(tester, <String, Object?>{
      'conclusion': 'runsOut',
      'runsOutAt': _soon,
      'earlyByMs': const Duration(days: 3).inMilliseconds,
    });
    expect(find.textContaining('3 days before the reset'), findsOneWidget);

    await _pump(tester, <String, Object?>{
      'conclusion': 'enough',
      'leftAtResetPercent': 20.2,
    });
    expect(
      find.text('Enough until the reset, with about 20% left'),
      findsOneWidget,
    );

    await _pump(tester, <String, Object?>{'conclusion': 'unknown'});
    expect(find.text('Not enough data to estimate yet'), findsOneWidget);
  });

  testWidgets('gives a five-hour limit its own line and marks the first', (
    tester,
  ) async {
    await _pump(
      tester,
      <String, Object?>{'conclusion': 'enough', 'periodLabel': 'Weekly'},
      shortForecasts: <Object?>[
        <String, Object?>{
          'conclusion': 'runsOut',
          'periodLabel': '5 Hour',
          'short': true,
          'soonest': true,
          'runsOutAt': _soon,
          'earlyByMs': const Duration(minutes: 40).inMilliseconds,
        },
      ],
    );
    expect(find.textContaining('Runs Out First · 5 Hour: '), findsOneWidget);
    expect(find.textContaining('40 minutes before the reset'), findsOneWidget);
    expect(find.text('Weekly: Enough at this pace'), findsOneWidget);
  });

  testWidgets('does not show a time that has passed', (tester) async {
    await _pump(tester, <String, Object?>{
      'conclusion': 'runsOut',
      'runsOutAt': 1,
    });
    expect(find.text('At this pace it is about to run out'), findsOneWidget);
  });

  testWidgets('says how far off estimates were and restores the defaults', (
    tester,
  ) async {
    final restored = <String>[];
    await _pump(tester, <String, Object?>{
      'conclusion': 'enough',
      'periodLabel': 'Weekly',
      'accuracy': <String, Object?>{
        'samples': 12,
        'errorPercent': 6.2,
        'adjusted': true,
      },
    }, onRestore: (forecast) async => restored.add(forecast.periodLabel));
    await tester.tap(find.text('Enough at this pace'));
    await tester.pumpAndSettle();
    expect(
      find.text('Recent 12 estimates were off by 6% on average'),
      findsOneWidget,
    );

    await tester.tap(find.text('Restore Defaults'));
    expect(restored, <String>['Weekly']);
  });

  testWidgets('shows nothing for an earlier Host', (tester) async {
    await _pump(tester, null);
    expect(tester.getSize(find.byType(AgentQuotaForecastSection)).height, 0);
  });

  testWidgets('reads the history only when opened, also when narrow', (
    tester,
  ) async {
    var reads = 0;
    await _pump(
      tester,
      <String, Object?>{'conclusion': 'enough', 'periodLabel': 'Weekly'},
      width: 220,
      loadHistory: (_) async {
        reads++;
        return AgentQuotaHistory.fromJson(<String, Object?>{
          'from': 0,
          'to': 100,
          'points': <Object?>[
            <String, Object?>{'at': 0, 'remainingPercent': 100},
            <String, Object?>{'at': 50, 'remainingPercent': 60},
          ],
        });
      },
    );
    expect(reads, 0);

    await tester.tap(find.text('Enough at this pace'));
    await tester.pumpAndSettle();

    expect(reads, 1);
    expect(find.byType(AgentQuotaForecastChart), findsOneWidget);
    // Without a fixed reset there is no even use to compare with.
    expect(find.text('Remaining'), findsOneWidget);
    expect(find.textContaining('Resets'), findsNothing);
    expect(tester.takeException(), isNull);
  });
}

Future<void> _pump(
  WidgetTester tester,
  Map<String, Object?>? forecast, {
  double width = 360,
  List<Object?>? shortForecasts,
  Future<void> Function(AgentQuotaForecast forecast)? onRestore,
  Future<AgentQuotaHistory> Function(AgentQuotaForecast forecast)? loadHistory,
}) {
  return tester.pumpWidget(
    MaterialApp(
      supportedLocales: supportedAleraLocales,
      localizationsDelegates: const <LocalizationsDelegate<dynamic>>[
        AleraLocalizationsDelegate(),
        ...GlobalMaterialLocalizations.delegates,
      ],
      theme: buildAleraDarkTheme(),
      home: Scaffold(
        body: SizedBox(
          width: width,
          child: SingleChildScrollView(
            child: AgentQuotaForecastSection(
              key: UniqueKey(),
              loadHistory: loadHistory,
              onRestore: onRestore,
              snapshot: AgentQuotaSnapshot.fromJson(<String, Object?>{
                'provider': 'codex',
                'accountId': 'default',
                'displayName': 'Codex',
                'status': 'ok',
                'updatedAt': 1_800_000_000_000,
                'forecast': ?forecast,
                'shortForecasts': ?shortForecasts,
              }),
            ),
          ),
        ),
      ),
    ),
  );
}
