import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/features/agent_quota/domain/agent_quota.dart';
import 'package:alera/src/features/agent_quota/domain/agent_quota_forecast.dart';
import 'package:alera/src/features/agent_quota/presentation/agent_quota_forecast_chart.dart';
import 'package:flutter/material.dart';

/// The forecast below one quota: a line, and its details once it is opened.
/// A quota without a forecast, as from an earlier Host, shows nothing.
class const AgentQuotaForecastSection({
  super.key,
  required final AgentQuotaSnapshot snapshot,

  /// Read only when the details are opened. Null where there is no history.
  final Future<AgentQuotaHistory> Function()? loadHistory,

  /// How long ago the quota was read, for places that do not say it already.
  final String? updatedAt,
}) extends StatefulWidget {
  @override
  State<AgentQuotaForecastSection> createState() =>
      _AgentQuotaForecastSectionState();
}

class _AgentQuotaForecastSectionState extends State<AgentQuotaForecastSection> {
  var _open = false;
  Future<AgentQuotaHistory>? _history;

  void _toggle() {
    setState(() {
      _open = !_open;
      _history = _open ? widget.loadHistory?.call() : null;
    });
  }

  @override
  Widget build(BuildContext context) {
    final forecast = widget.snapshot.forecast;
    if (forecast == null || widget.snapshot.status != AgentQuotaStatus.ok) {
      return const SizedBox.shrink();
    }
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
                child: Text(
                  quotaForecastConclusion(context, forecast),
                  style: forecast.isWarning
                      ? small?.copyWith(color: AleraTokens.warning)
                      : small,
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

String quotaForecastConclusion(
  BuildContext context,
  AgentQuotaForecast forecast,
) {
  final runsOutAt = forecast.runsOutAt;
  final earlyBy = forecast.earlyBy;
  final left = forecast.leftAtResetPercent;
  return switch (forecast.conclusion) {
    AgentQuotaConclusion.runsOut when runsOutAt != null && earlyBy != null =>
      context.trTemplate(
        'At this pace it runs out around {date}, {span} before the reset',
        <String, String>{
          'date': quotaForecastDate(runsOutAt),
          'span': _span(context, earlyBy),
        },
      ),
    AgentQuotaConclusion.runsOut when runsOutAt != null => context.trTemplate(
      'At this pace it runs out around {date}',
      <String, String>{'date': quotaForecastDate(runsOutAt)},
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
  final periods = forecast.fiveHourPeriodsLeft;
  final share = forecast.usePerPeriodPercent;
  return <String>[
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
    if (forecast.workSamplesNeeded)
      context.tr('Not enough finished work to tell what one piece takes'),
  ];
}

List<String> _workLines(BuildContext context, AgentQuotaWork work) {
  var name = work.model == 'unknown' ? context.tr('Unknown model') : work.model;
  if (work.effort != 'unknown' && work.effort.isNotEmpty) {
    name = '$name (${work.effort})';
  }
  final week = work.weekPercent;
  final now = work.moreNow;
  final untilReset = work.moreUntilReset;
  return <String>[
    if (week != null)
      context.trTemplate(
        '{name}: one piece of work takes about {percent}% of the week',
        <String, String>{'name': name, 'percent': _plain(week)},
      ),
    if (now != null)
      context.trTemplate('{name}: about {count} more fit now', <String, String>{
        'name': name,
        'count': '$now',
      }),
    if (untilReset != null)
      context.trTemplate(
        '{name}: about {count} more fit until the reset',
        <String, String>{'name': name, 'count': '$untilReset'},
      ),
  ];
}

String _span(BuildContext context, Duration span) {
  final minutes = span.inMinutes;
  final (one, many, count) = minutes >= 48 * 60
      ? ('1 day', '{count} days', (minutes / (24 * 60)).round())
      : minutes >= 60
      ? ('1 hour', '{count} hours', (minutes / 60).round())
      : ('1 minute', '{count} minutes', minutes < 1 ? 1 : minutes);
  return context.trTemplate(count == 1 ? one : many, <String, String>{
    'count': '$count',
  });
}

String _plain(double value) => value == value.roundToDouble()
    ? '${value.round()}'
    : value.toStringAsFixed(1);
