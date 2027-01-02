/// The forecast that the Host sends with a quota row. Every figure is counted
/// by the Host and only shown by an app.
enum QuotaConclusion { runsOut, enough, usedUp, unknown }

class const QuotaForecast({
  required final QuotaConclusion conclusion,
  required final String periodLabel,

  /// A limit of five hours or a day, told with times of day.
  final bool short = false,

  /// The limit of the account that ends first.
  final bool soonest = false,
  final int? previousPeriodCount,

  /// How far off the estimates of this limit were. Null with an earlier Host
  /// and for a limit without fixed periods.
  final QuotaAccuracy? accuracy,
  final DateTime? runsOutAt,
  final Duration? earlyBy,
  final double? leftAtResetPercent,
  final double? aheadPercent,
  final double? dailyTargetPercent,
  final double? todayUsedPercent,
  final double? todayLeftPercent,
  final QuotaUsageBreakdown? usageBreakdown,
  final double? fiveHourPeriodsLeft,
  final double? usePerPeriodPercent,
  final bool workSamplesNeeded = false,
  final String? workUsageStatus,
  final QuotaWorkEstimateAccuracy? workEstimateAccuracy,
  final double? workerSharePercent,
  final List<QuotaWork> usualWork = const <QuotaWork>[],
}) {
  factory fromJson(Map<String, Object?> json) {
    final runsOutAt = json['runsOutAt'];
    final earlyBy = json['earlyByMs'];
    return QuotaForecast(
      conclusion: QuotaConclusion.values.firstWhere(
        (value) => value.name == json['conclusion'],
        orElse: () => QuotaConclusion.unknown,
      ),
      periodLabel: json['periodLabel'] as String? ?? '',
      short: json['short'] == true,
      soonest: json['soonest'] == true,
      previousPeriodCount: switch (json['previousPeriodCount']) {
        final int count when json['basis'] == 'previousPeriods' && count > 0 =>
          count,
        _ => null,
      },
      accuracy: switch (json['accuracy']) {
        final Map value => QuotaAccuracy.fromJson(
          Map<String, Object?>.from(value),
        ),
        _ => null,
      },
      runsOutAt: runsOutAt is int
          ? DateTime.fromMillisecondsSinceEpoch(runsOutAt, isUtc: true)
          : null,
      earlyBy: earlyBy is int ? Duration(milliseconds: earlyBy) : null,
      leftAtResetPercent: _number(json['leftAtResetPercent']),
      aheadPercent: _number(json['aheadPercent']),
      dailyTargetPercent: _number(json['dailyTargetPercent']),
      todayUsedPercent: _number(json['todayUsedPercent']),
      todayLeftPercent: _number(json['todayLeftPercent']),
      usageBreakdown: switch (json['usageBreakdown']) {
        final Map value => QuotaUsageBreakdown.fromJson(
          Map<String, Object?>.from(value),
        ),
        _ => null,
      },
      fiveHourPeriodsLeft: _number(json['fiveHourPeriodsLeft']),
      usePerPeriodPercent: _number(json['usePerPeriodPercent']),
      workSamplesNeeded: json['workSamplesNeeded'] != null,
      workUsageStatus: json['workUsageStatus'] as String?,
      workEstimateAccuracy: switch (json['workEstimateAccuracy']) {
        final Map value => QuotaWorkEstimateAccuracy.fromJson(
          Map<String, Object?>.from(value),
        ),
        _ => null,
      },
      workerSharePercent: _number(json['workerSharePercent']),
      usualWork: <QuotaWork>[
        if (json['usualWork'] case final List<Object?> items)
          for (final item in items)
            if (item is Map)
              QuotaWork.fromJson(Map<String, Object?>.from(item)),
      ],
    );
  }

  /// Whether the quota ends before it is given again.
  bool get isWarning =>
      conclusion == QuotaConclusion.runsOut ||
      conclusion == QuotaConclusion.usedUp;
}

class const QuotaAccuracy({
  final int samples = 0,

  /// Absent while there is too little record.
  final double? errorPercent,

  /// Whether other settings than the built-in ones are in use.
  final bool adjusted = false,

  /// `adjusted`, `reverted` or `restored`, and when.
  final String? change,
  final DateTime? changedAt,
}) {
  factory fromJson(Map<String, Object?> json) {
    final changedAt = json['changedAt'];
    return QuotaAccuracy(
      samples: json['samples'] as int? ?? 0,
      errorPercent: _number(json['errorPercent']),
      adjusted: json['adjusted'] == true,
      change: json['change'] as String?,
      changedAt: changedAt is int
          ? DateTime.fromMillisecondsSinceEpoch(changedAt, isUtc: true)
          : null,
    );
  }
}

class const QuotaUsageBreakdown({
  final bool estimated = true,
  final double? leadPercent,
  final double? workersPercent,
  final double? otherPercent,
}) {
  factory fromJson(Map<String, Object?> json) {
    return QuotaUsageBreakdown(
      estimated: json['estimated'] != false,
      leadPercent: _number(json['leadPercent']),
      workersPercent: _number(json['workersPercent']),
      otherPercent: _number(json['otherPercent']),
    );
  }
}

class const QuotaWorkEstimateAccuracy({
  final int samples = 0,
  final double? meanAbsErrorPercent,
  final double? withinP80Percent,
}) {
  factory fromJson(Map<String, Object?> json) {
    return QuotaWorkEstimateAccuracy(
      samples: json['samples'] as int? ?? 0,
      meanAbsErrorPercent: _number(json['meanAbsErrorPercent']),
      withinP80Percent: _number(json['withinP80Percent']),
    );
  }
}

class const QuotaWork({
  required final String model,
  required final String effort,
  final double? weekPercent,
  final double? p50WeekPercent,
  final double? p80WeekPercent,
  final int? moreNow,
  final bool moreNowCapped = false,
  final int? moreUntilReset,
  final bool moreUntilResetCapped = false,
}) {
  factory fromJson(Map<String, Object?> json) {
    return QuotaWork(
      model: json['model'] as String? ?? 'unknown',
      effort: json['effort'] as String? ?? 'unknown',
      weekPercent: _number(json['weekPercent']),
      p50WeekPercent: _number(json['p50WeekPercent']),
      p80WeekPercent: _number(json['p80WeekPercent']),
      moreNow: json['moreNow'] as int?,
      moreNowCapped: json['moreNowCapped'] == true,
      moreUntilReset: json['moreUntilReset'] as int?,
      moreUntilResetCapped: json['moreUntilResetCapped'] == true,
    );
  }
}

/// What was left of one limit over its present week.
class const QuotaHistory({
  required final DateTime from,
  required final DateTime to,
  final bool evenUse = false,
  final DateTime? resetsAt,
  final List<QuotaHistoryPoint> points = const <QuotaHistoryPoint>[],
}) {
  factory fromJson(Map<String, Object?> json) {
    DateTime time(Object? value) => DateTime.fromMillisecondsSinceEpoch(
      value is int ? value : 0,
      isUtc: true,
    );
    return QuotaHistory(
      from: time(json['from']),
      to: time(json['to']),
      evenUse: json['evenUse'] == true,
      resetsAt: json['resetsAt'] is int ? time(json['resetsAt']) : null,
      points: <QuotaHistoryPoint>[
        if (json['points'] case final List<Object?> items)
          for (final item in items)
            if (item is Map)
              QuotaHistoryPoint(
                at: time(item['at']),
                remainingPercent: _number(item['remainingPercent']) ?? 0,
              ),
      ],
    );
  }
}

class const QuotaHistoryPoint({
  required final DateTime at,
  required final double remainingPercent,
});

double? _number(Object? value) => value is num ? value.toDouble() : null;
