import 'package:alera_mobile/src/app/theme/alera_theme.dart';
import 'package:alera_mobile/src/features/quotas/domain/quota_forecast.dart';
import 'package:alera_mobile/src/features/quotas/domain/quota_snapshot.dart';
import 'package:alera_mobile/src/features/quotas/presentation/quota_forecast_chart.dart';
import 'package:alera_mobile/src/features/quotas/presentation/quota_forecast_section.dart';
import 'package:flutter/material.dart';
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

  testWidgets('shows the basis only when the Host gives previous periods', (
    tester,
  ) async {
    await _pump(tester, <String, Object?>{
      'conclusion': 'enough',
      'basis': 'previousPeriods',
      'previousPeriodCount': 3,
    });
    expect(
      find.textContaining('Estimated from 3 previous periods'),
      findsOneWidget,
    );

    await _pump(tester, <String, Object?>{'conclusion': 'enough'});
    expect(find.text('Enough at this pace'), findsOneWidget);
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

  testWidgets('says how far off estimates were and offers no restore', (
    tester,
  ) async {
    await _pump(tester, <String, Object?>{
      'conclusion': 'enough',
      'accuracy': <String, Object?>{'samples': 1, 'adjusted': true},
    });
    await tester.tap(find.text('Enough at this pace'));
    await tester.pumpAndSettle();
    expect(find.text('Still gathering records'), findsOneWidget);
    expect(find.text('Restore Defaults'), findsNothing);
  });

  testWidgets('shows nothing for an earlier Host', (tester) async {
    await _pump(tester, null);
    expect(tester.getSize(find.byType(QuotaForecastSection)).height, 0);
  });

  testWidgets('does not overflow a narrow phone', (tester) async {
    tester.view.physicalSize = const Size(280, 640);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await _pump(tester, <String, Object?>{
      'conclusion': 'runsOut',
      'periodLabel': 'Claude Opus weekly',
      'runsOutAt': _soon,
      'earlyByMs': const Duration(days: 3).inMilliseconds,
      'usualWork': <Object?>[
        <String, Object?>{
          'model': 'a-model-with-a-very-long-name-of-a-provider',
          'effort': 'high',
          'weekPercent': 2.5,
          'moreUntilReset': 12,
        },
      ],
    });

    await tester.tap(find.textContaining('before the reset'));
    await tester.pumpAndSettle();

    expect(find.byType(QuotaForecastChart), findsOneWidget);
    // Without a fixed reset there is no even use to compare with.
    expect(find.text('Remaining'), findsOneWidget);
    expect(find.textContaining('Resets'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('shows daily target and usage breakdown when provided', (
    tester,
  ) async {
    await _pump(tester, <String, Object?>{
      'conclusion': 'enough',
      'dailyTargetPercent': 20.0,
      'todayUsedPercent': 8.5,
      'todayLeftPercent': 11.5,
      'usageBreakdown': <String, Object?>{
        'estimated': true,
        'workersPercent': 10.0,
        'otherPercent': 6.0,
      },
    });
    await tester.tap(find.text('Enough at this pace'));
    await tester.pumpAndSettle();
    expect(
      find.text('Today: 8.5% used, 11.5% left (target 20%)'),
      findsOneWidget,
    );
    expect(
      find.text('Usage (estimate): Lead -, Workers 10%, Other 6%'),
      findsOneWidget,
    );
  });
}

String _english(String source, [Map<String, Object?> values = const {}]) =>
    values.entries.fold(
      source,
      (text, value) => text.replaceAll('{${value.key}}', '${value.value}'),
    );

Future<void> _pump(
  WidgetTester tester,
  Map<String, Object?>? forecast, {
  List<Object?>? shortForecasts,
}) {
  return tester.pumpWidget(
    MaterialApp(
      theme: buildAleraMobileDarkTheme(),
      home: Scaffold(
        body: SingleChildScrollView(
          child: QuotaForecastSection(
            key: UniqueKey(),
            translate: _english,
            loadHistory: (_) async => QuotaHistory.fromJson(<String, Object?>{
              'from': 0,
              'to': 100,
              'points': <Object?>[
                <String, Object?>{'at': 0, 'remainingPercent': 100},
                <String, Object?>{'at': 50, 'remainingPercent': 60},
              ],
            }),
            snapshot: QuotaSnapshot.fromJson(<String, Object?>{
              'provider': 'codex',
              'status': 'ok',
              'forecast': ?forecast,
              'shortForecasts': ?shortForecasts,
            }),
          ),
        ),
      ),
    ),
  );
}
