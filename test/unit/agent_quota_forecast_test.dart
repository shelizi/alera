import 'package:alera/src/features/agent_quota/domain/agent_quota_forecast.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('reads the usual work and when the estimate settings changed', () {
    final forecast = AgentQuotaForecast.fromJson(<String, Object?>{
      'conclusion': 'runsOut',
      'periodLabel': 'Week',
      'accuracy': <String, Object?>{
        'samples': 3,
        'errorPercent': 4,
        'adjusted': true,
        'change': 'adjusted',
        'changedAt': 1000,
      },
      'usualWork': <Object?>[
        <String, Object?>{
          'model': 'opus',
          'effort': 'high',
          'weekPercent': 2,
          'moreNow': 5,
          'moreUntilReset': 7,
        },
        <String, Object?>{},
        'not a work',
      ],
    });

    expect(
      forecast.accuracy?.changedAt,
      DateTime.fromMillisecondsSinceEpoch(1000, isUtc: true),
    );
    expect(forecast.usualWork, hasLength(2));
    final work = forecast.usualWork.first;
    expect((work.model, work.effort, work.weekPercent), ('opus', 'high', 2.0));
    expect((work.moreNow, work.moreUntilReset), (5, 7));
    final unnamed = forecast.usualWork.last;
    expect((unnamed.model, unnamed.effort), ('unknown', 'unknown'));
    expect(unnamed.weekPercent, isNull);
  });

  test('reads a conclusion it does not know as unknown', () {
    final forecast = AgentQuotaForecast.fromJson(<String, Object?>{
      'conclusion': 'later',
    });

    expect(forecast.conclusion, AgentQuotaConclusion.unknown);
    expect(forecast.isWarning, isFalse);
  });
}
