import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/features/agent_quota/domain/agent_quota.dart';
import 'package:alera/src/features/agent_quota/domain/agent_quota_forecast.dart';
import 'package:alera/src/features/agent_quota/presentation/agent_quota_forecast_chart.dart';
import 'package:flutter/material.dart';

/// The forecasts of one account: a line for each limit, and its details once
/// it is opened. Nothing for a quota without them, as from an earlier Host.
class const AgentQuotaForecastSection({
  super.key,
  required final AgentQuotaSnapshot snapshot,

  /// Read only when the details are opened. Null where there is no history.
  final Future<AgentQuotaHistory> Function(AgentQuotaForecast forecast)?
  loadHistory,

  /// How long ago the quota was read, for places that do not say it already.
  final String? updatedAt,

  /// Puts the built-in estimate settings back. Null where that is not offered.
  final Future<void> Function(AgentQuotaForecast forecast)? onRestore,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final forecasts = <AgentQuotaForecast>[
      ...snapshot.shortForecasts,
      ?snapshot.forecast,
    ];
    if (snapshot.status != AgentQuotaStatus.ok || forecasts.isEmpty) {
      return const SizedBox.shrink();
    }
    return Column(
      crossAxisAlignment: .stretch,
      children: <Widget>[
        for (final forecast in forecasts)
          _ForecastLine(
            key: ValueKey<String>(forecast.periodLabel),
            forecast: forecast,
            named: forecasts.length > 1 || forecast.short,
            loadHistory: loadHistory,
            updatedAt: updatedAt,
            readAt: snapshot.updatedAt,
            onRestore: onRestore,
          ),
      ],
    );
  }
}

class const _ForecastLine({
  super.key,
  required final AgentQuotaForecast forecast,

  /// Whether the line says which limit it is about.
  required final bool named,

  /// When the quota was read. A newer reading has more history.
  required final DateTime readAt,
  final Future<AgentQuotaHistory> Function(AgentQuotaForecast forecast)?
  loadHistory,
  final String? updatedAt,
  final Future<void> Function(AgentQuotaForecast forecast)? onRestore,
}) extends StatefulWidget {
  @override
  State<_ForecastLine> createState() => _ForecastLineState();
}

class _ForecastLineState extends State<_ForecastLine> {
  var _open = false;
  Future<AgentQuotaHistory>? _history;

  @override
  void didUpdateWidget(_ForecastLine oldWidget) {
    super.didUpdateWidget(oldWidget);
    // The chart already shown stays until the new one is read.
    if (_open && oldWidget.readAt != widget.readAt) {
      _history = widget.loadHistory?.call(widget.forecast);
    }
  }

  void _toggle() {
    setState(() {
      _open = !_open;
      _history = _open ? widget.loadHistory?.call(widget.forecast) : null;
    });
  }

  @override
  Widget build(BuildContext context) {
    final forecast = widget.forecast;
    final small = Theme.of(context).textTheme.bodySmall
        ?.copyWith(fontSize: 11, color: AleraTokens.foregroundMuted);
    final faint = small?.copyWith(color: AleraTokens.foregroundFaint);
    final updatedAt = widget.updatedAt;
    return Padding(
      padding: const EdgeInsets.only(top: AleraTokens.space4),
      child: Column(
        crossAxisAlignment: .stretch,
        children: <Widget>[
          Semantics(
            button: true,
            expanded: _open,
            child: MouseRegion(
              cursor: SystemMouseCursors.click,
              child: GestureDetector(
                behavior: HitTestBehavior.opaque,
                onTap: _toggle,
                child: Row(
                  children: <Widget>[
                    Expanded(
                      child: Text(
                        quotaForecastLine(
                          context,
                          forecast,
                          named: widget.named,
                        ),
                        style: forecast.isWarning
                            ? small?.copyWith(color: AleraTokens.warning)
                            : small,
                      ),
                    ),
                    Icon(
                      _open ? AleraIcons.chevronUp : AleraIcons.chevronDown,
                      size: 12,
                      color: AleraTokens.foregroundFaint,
                    ),
                  ],
                ),
              ),
            ),
          ),
          if (_open) ...<Widget>[
            const SizedBox(height: AleraTokens.space4),
            Text(
              '${context.tr('Estimate')} · ${forecast.periodLabel}',
              style: faint,
            ),
            for (final line in quotaForecastDetails(context, forecast))
              Text(line, style: small),
            if (updatedAt != null) Text(updatedAt, style: faint),
            if (widget.onRestore case final restore?
                when forecast.accuracy?.adjusted ?? false)
              Align(
                alignment: Alignment.centerLeft,
                child: TextButton(
                  onPressed: () => restore(forecast),
                  child: Text(context.tr('Restore Defaults')),
                ),
              ),
            if (_history case final history?)
              FutureBuilder<AgentQuotaHistory>(
                future: history,
                builder: (context, result) {
                  final data = result.data;
                  if (data != null && data.points.isNotEmpty) {
                    return AgentQuotaForecastChart(history: data);
                  }
                  return Text(
                    context.tr(
                      result.connectionState == ConnectionState.done
                          ? 'No history yet'
                          : 'Reading history…',
                    ),
                    style: faint,
                  );
                },
              ),
          ],
        ],
      ),
    );
  }
}

/// The line of one limit, named where the account has more than one.
String quotaForecastLine(
  BuildContext context,
  AgentQuotaForecast forecast, {
  required bool named,
}) {
  var text = quotaForecastConclusion(context, forecast);
  if (named) text = '${forecast.periodLabel}: $text';
  if (forecast.soonest) text = '${context.tr('Runs Out First')} · $text';
  if (forecast.previousPeriodCount case final count?) {
    final basis = context.trTemplate(
      'Estimated from {count} previous periods',
      <String, String>{'count': '$count'},
    );
    text = '$text · $basis';
  }
  return text;
}

String quotaForecastConclusion(
  BuildContext context,
  AgentQuotaForecast forecast,
) {
  final runsOutAt = forecast.runsOutAt;
  final earlyBy = forecast.earlyBy;
  final left = forecast.leftAtResetPercent;
  // A time that has passed says nothing any more.
  if (forecast.conclusion == AgentQuotaConclusion.runsOut &&
      (runsOutAt == null || !runsOutAt.isAfter(DateTime.now()))) {
    return context.tr('At this pace it is about to run out');
  }
  return switch (forecast.conclusion) {
    AgentQuotaConclusion.runsOut when runsOutAt != null && earlyBy != null =>
      context.trTemplate(
        'At this pace it runs out around {date}, {span} before the reset',
        <String, String>{
          'date': _when(forecast, runsOutAt),
          'span': _span(context, earlyBy, short: forecast.short),
        },
      ),
    AgentQuotaConclusion.runsOut when runsOutAt != null => context.trTemplate(
      'At this pace it runs out around {date}',
      <String, String>{'date': _when(forecast, runsOutAt)},
    ),
    AgentQuotaConclusion.enough when left != null => context.trTemplate(
      'Enough until the reset, with about {percent}% left',
      <String, String>{'percent': '${left.round()}'},
    ),
    AgentQuotaConclusion.enough => context.tr('Enough at this pace'),
    AgentQuotaConclusion.usedUp => context.tr('This quota is used up'),
    _ => context.tr('Not enough data to estimate yet'),
  };
}

List<String> quotaForecastDetails(
  BuildContext context,
  AgentQuotaForecast forecast,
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
      context.trTemplate(
        'Today: {used}% used, {left}% left (target {target}%)',
        <String, String>{
          'used': _plain(todayUsed),
          'left': _plain(todayLeft),
          'target': _plain(dailyTarget),
        },
      )
    else if (dailyTarget != null)
      context.trTemplate('Daily target: about {target}%', <String, String>{
        'target': _plain(dailyTarget),
      }),
    if (breakdown != null)
      context.trTemplate(
        'Usage (estimate): Lead {lead}, Workers {workers}, Other {other}',
        <String, String>{
          'lead': _percentOrDash(breakdown.leadPercent),
          'workers': _percentOrDash(breakdown.workersPercent),
          'other': _percentOrDash(breakdown.otherPercent),
        },
      ),
    if (ahead != null)
      ahead.abs().round() == 0
          ? context.tr('On an even pace')
          : context.trTemplate(
              ahead > 0
                  ? '{percent}% ahead of an even pace'
                  : '{percent}% behind an even pace',
              <String, String>{'percent': '${ahead.abs().round()}'},
            ),
    if (periods != null)
      context.trTemplate(
        'Five-hour periods until the reset: {count}',
        <String, String>{'count': _plain(periods)},
      ),
    if (share != null)
      context.trTemplate(
        'Use about {percent}% of each five-hour period',
        <String, String>{'percent': '${share.round()}'},
      ),
    for (final work in forecast.usualWork) ..._workLines(context, work),
    if (forecast.workUsageStatus == 'noData')
      context.tr('No token usage data for this Agent')
    else if (forecast.workSamplesNeeded)
      context.tr('Not enough finished work to tell what one piece takes'),
    if (forecast.workEstimateAccuracy case final workAccuracy?
        when workAccuracy.meanAbsErrorPercent != null &&
            workAccuracy.withinP80Percent != null)
      context.trTemplate(
        'Recent {count} work estimates were off by {percent}% on average ({within}% within p80)',
        <String, String>{
          'count': '${workAccuracy.samples}',
          'percent': _plainWork(workAccuracy.meanAbsErrorPercent!),
          'within': '${workAccuracy.withinP80Percent!.round()}',
        },
      ),
    if (forecast.accuracy case final accuracy?)
      ..._accuracyLines(context, accuracy),
  ];
}

List<String> _accuracyLines(BuildContext context, AgentQuotaAccuracy accuracy) {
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
      context.tr('Still gathering records')
    else
      context.trTemplate(
        'Recent {count} estimates were off by {percent}% on average',
        <String, String>{
          'count': '${accuracy.samples}',
          'percent': '${error.round()}',
        },
      ),
    if (change != null && changedAt != null)
      context.trTemplate(change, <String, String>{
        'date': quotaForecastDate(changedAt),
      }),
  ];
}

List<String> _workLines(BuildContext context, AgentQuotaWork work) {
  var name = work.model == 'unknown' ? context.tr('Unknown model') : work.model;
  if (work.effort != 'unknown' && work.effort.isNotEmpty) {
    name = '$name (${work.effort})';
  }
  final p50 = work.p50WeekPercent ?? work.weekPercent;
  final p80 = work.p80WeekPercent;
  final now = work.moreNow;
  final untilReset = work.moreUntilReset;
  return <String>[
    if (p50 != null && p80 != null && (p80 - p50).abs() > 0.005)
      context.trTemplate(
        '{name}: median {p50}% of the week (p80 {p80}%)',
        <String, String>{
          'name': name,
          'p50': _plainWork(p50),
          'p80': _plainWork(p80),
        },
      )
    else if (p50 != null)
      context.trTemplate(
        '{name}: one piece of work takes about {percent}% of the week',
        <String, String>{'name': name, 'percent': _plainWork(p50)},
      ),
    if (now != null)
      context.trTemplate('{name}: about {count} more fit now', <String, String>{
        'name': name,
        'count': work.moreNowCapped ? '$now+' : '$now',
      }),
    if (untilReset != null)
      context.trTemplate(
        '{name}: about {count} more fit until the reset',
        <String, String>{
          'name': name,
          'count': work.moreUntilResetCapped ? '$untilReset+' : '$untilReset',
        },
      ),
  ];
}

String _when(AgentQuotaForecast forecast, DateTime at) =>
    forecast.short ? quotaForecastTime(at) : quotaForecastDate(at);

String _span(BuildContext context, Duration span, {required bool short}) {
  final minutes = span.inMinutes;
  final (one, many, count) = minutes >= 48 * 60
      ? ('1 day', '{count} days', (minutes / (24 * 60)).round())
      : minutes >= (short ? 120 : 60)
      ? ('1 hour', '{count} hours', (minutes / 60).round())
      : ('1 minute', '{count} minutes', minutes < 1 ? 1 : minutes);
  return context.trTemplate(count == 1 ? one : many, <String, String>{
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
