import 'package:alera_mobile/src/features/quotas/domain/quota_forecast.dart';

/// The translator of the app that shows a forecast: the phone or the web.
typedef QuotaTranslate = String Function(
  String source, [
  Map<String, Object?> values,
]);

/// A date and time as this device writes them.
String quotaForecastDate(DateTime at) {
  final local = at.toLocal();
  String two(int value) => value.toString().padLeft(2, '0');
  return '${local.month}/${local.day} ${two(local.hour)}:${two(local.minute)}';
}

String quotaForecastTime(DateTime at) {
  final local = at.toLocal();
  String two(int value) => value.toString().padLeft(2, '0');
  return '${two(local.hour)}:${two(local.minute)}';
}

/// The line of one limit, named where the account has more than one.
String quotaForecastLine(
  QuotaTranslate translate,
  QuotaForecast forecast, {
  required bool named,
}) {
  var text = quotaForecastConclusion(translate, forecast);
  if (named) text = '${translate(forecast.periodLabel)}: $text';
  if (forecast.soonest) text = '${translate('Runs Out First')} · $text';
  if (forecast.previousPeriodCount case final count?) {
    final basis = translate(
      'Estimated from {count} previous periods',
      <String, Object?>{'count': count},
    );
    text = '$text · $basis';
  }
  return text;
}

String quotaForecastConclusion(
  QuotaTranslate translate,
  QuotaForecast forecast,
) {
  final runsOutAt = forecast.runsOutAt;
  final earlyBy = forecast.earlyBy;
  final left = forecast.leftAtResetPercent;
  // A time that has passed says nothing any more.
  if (forecast.conclusion == QuotaConclusion.runsOut &&
      (runsOutAt == null || !runsOutAt.isAfter(DateTime.now()))) {
    return translate('At this pace it is about to run out');
  }
  return switch (forecast.conclusion) {
    QuotaConclusion.runsOut when runsOutAt != null && earlyBy != null =>
      translate(
        'At this pace it runs out around {date}, {span} before the reset',
        <String, Object?>{
          'date': _when(forecast, runsOutAt),
          'span': _span(translate, earlyBy, short: forecast.short),
        },
      ),
    QuotaConclusion.runsOut when runsOutAt != null => translate(
      'At this pace it runs out around {date}',
      <String, Object?>{'date': _when(forecast, runsOutAt)},
    ),
    QuotaConclusion.enough when left != null => translate(
      'Enough until the reset, with about {percent}% left',
      <String, Object?>{'percent': '${left.round()}'},
    ),
    QuotaConclusion.enough => translate('Enough at this pace'),
    QuotaConclusion.usedUp => translate('This quota is used up'),
    _ => translate('Not enough data to estimate yet'),
  };
}

List<String> quotaForecastDetails(
  QuotaTranslate translate,
  QuotaForecast forecast,
) {
  final ahead = forecast.aheadPercent;
  final dailyTarget = forecast.dailyTargetPercent;
  final todayUsed = forecast.todayUsedPercent;
  final todayLeft = forecast.todayLeftPercent;
  final breakdown = forecast.usageBreakdown;
  final periods = forecast.fiveHourPeriodsLeft;
  final share = forecast.usePerPeriodPercent;
  return <String>[
    if (dailyTarget != null && todayUsed != null && todayLeft != null)
      translate(
        'Today: {used}% used, {left}% left (target {target}%)',
        <String, Object?>{
          'used': _plain(todayUsed),
          'left': _plain(todayLeft),
          'target': _plain(dailyTarget),
        },
      )
    else if (dailyTarget != null)
      translate('Daily target: about {target}%', <String, Object?>{
        'target': _plain(dailyTarget),
      }),
    if (breakdown != null)
      translate(
        'Usage (estimate): Lead {lead}, Workers {workers}, Other {other}',
        <String, Object?>{
          'lead': _percentOrDash(breakdown.leadPercent),
          'workers': _percentOrDash(breakdown.workersPercent),
          'other': _percentOrDash(breakdown.otherPercent),
        },
      ),
    if (ahead != null)
      ahead.abs().round() == 0
          ? translate('On an even pace')
          : translate(
              ahead > 0
                  ? '{percent}% ahead of an even pace'
                  : '{percent}% behind an even pace',
              <String, Object?>{'percent': '${ahead.abs().round()}'},
            ),
    if (periods != null)
      translate('Five-hour periods until the reset: {count}', <String, Object?>{
        'count': _plain(periods),
      }),
    if (share != null)
      translate(
        'Use about {percent}% of each five-hour period',
        <String, Object?>{'percent': '${share.round()}'},
      ),
    for (final work in forecast.usualWork) ..._workLines(translate, work),
    if (forecast.workUsageStatus == 'noData')
      translate('No token usage data for this Agent')
    else if (forecast.workSamplesNeeded)
      translate('Not enough finished work to tell what one piece takes'),
    if (forecast.workEstimateAccuracy case final workAccuracy?
        when workAccuracy.meanAbsErrorPercent != null &&
            workAccuracy.withinP80Percent != null)
      translate(
        'Recent {count} work estimates were off by {percent}% on average ({within}% within p80)',
        <String, Object?>{
          'count': '${workAccuracy.samples}',
          'percent': _plainWork(workAccuracy.meanAbsErrorPercent!),
          'within': '${workAccuracy.withinP80Percent!.round()}',
        },
      ),
    if (forecast.accuracy case final accuracy?)
      ..._accuracyLines(translate, accuracy),
  ];
}

List<String> _accuracyLines(QuotaTranslate translate, QuotaAccuracy accuracy) {
  final error = accuracy.errorPercent;
  final changedAt = accuracy.changedAt;
  final change = switch (accuracy.change) {
    'adjusted' => 'Estimates were adjusted on {date}',
    'reverted' => 'Estimates went back to the defaults on {date}',
    'restored' => 'Defaults were restored on {date}',
    _ => null,
  };
  return <String>[
    if (error == null)
      translate('Still gathering records')
    else
      translate(
        'Recent {count} estimates were off by {percent}% on average',
        <String, Object?>{
          'count': '${accuracy.samples}',
          'percent': '${error.round()}',
        },
      ),
    if (change != null && changedAt != null)
      translate(change, <String, Object?>{
        'date': quotaForecastDate(changedAt),
      }),
  ];
}

List<String> _workLines(QuotaTranslate translate, QuotaWork work) {
  var name = work.model == 'unknown' ? translate('Unknown model') : work.model;
  if (work.effort != 'unknown' && work.effort.isNotEmpty) {
    name = '$name (${work.effort})';
  }
  final p50 = work.p50WeekPercent ?? work.weekPercent;
  final p80 = work.p80WeekPercent;
  final now = work.moreNow;
  final untilReset = work.moreUntilReset;
  return <String>[
    if (p50 != null && p80 != null && (p80 - p50).abs() > 0.005)
      translate(
        '{name}: median {p50}% of the week (p80 {p80}%)',
        <String, Object?>{
          'name': name,
          'p50': _plainWork(p50),
          'p80': _plainWork(p80),
        },
      )
    else if (p50 != null)
      translate(
        '{name}: one piece of work takes about {percent}% of the week',
        <String, Object?>{'name': name, 'percent': _plainWork(p50)},
      ),
    if (now != null)
      translate('{name}: about {count} more fit now', <String, Object?>{
        'name': name,
        'count': work.moreNowCapped ? '$now+' : '$now',
      }),
    if (untilReset != null)
      translate(
        '{name}: about {count} more fit until the reset',
        <String, Object?>{
          'name': name,
          'count': work.moreUntilResetCapped ? '$untilReset+' : '$untilReset',
        },
      ),
  ];
}

String _when(QuotaForecast forecast, DateTime at) =>
    forecast.short ? quotaForecastTime(at) : quotaForecastDate(at);

String _span(QuotaTranslate translate, Duration span, {required bool short}) {
  final minutes = span.inMinutes;
  final (one, many, count) = minutes >= 48 * 60
      ? ('1 day', '{count} days', (minutes / (24 * 60)).round())
      : minutes >= (short ? 120 : 60)
      ? ('1 hour', '{count} hours', (minutes / 60).round())
      : ('1 minute', '{count} minutes', minutes < 1 ? 1 : minutes);
  return translate(count == 1 ? one : many, <String, Object?>{
    'count': '$count',
  });
}

String _plain(double value) => value == value.roundToDouble()
    ? '${value.round()}'
    : value.toStringAsFixed(1);

String _percentOrDash(double? value) =>
    value == null ? '-' : '${_plain(value)}%';

String _plainWork(double value) {
  if (value == value.roundToDouble()) return '${value.round()}';
  final one = double.parse(value.toStringAsFixed(1));
  if ((value - one).abs() < 0.005) return value.toStringAsFixed(1);
  return value.toStringAsFixed(2);
}
