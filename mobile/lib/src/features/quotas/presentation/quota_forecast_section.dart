import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/quotas/domain/quota_forecast.dart';
import 'package:alera_mobile/src/features/quotas/domain/quota_snapshot.dart';
import 'package:alera_mobile/src/features/quotas/presentation/quota_forecast_chart.dart';
import 'package:alera_mobile/src/features/quotas/presentation/quota_forecast_words.dart';
import 'package:flutter/material.dart';

/// The forecasts of one account: a line for each limit, and its details once
/// it is opened. Nothing for a quota without them, as from an earlier Host.
class const QuotaForecastSection({
  super.key,
  required final QuotaSnapshot snapshot,
  required final QuotaTranslate translate,

  /// Read only when the details are opened.
  required final Future<QuotaHistory> Function(QuotaForecast forecast)
  loadHistory,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final forecasts = <QuotaForecast>[
      ...snapshot.shortForecasts,
      ?snapshot.forecast,
    ];
    if (snapshot.status != 'ok' || forecasts.isEmpty) {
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
            translate: translate,
            loadHistory: loadHistory,
            readAt: snapshot.updatedAt,
          ),
      ],
    );
  }
}

class const _ForecastLine({
  super.key,
  required final QuotaForecast forecast,

  /// Whether the line says which limit it is about.
  required final bool named,

  /// When the quota was read. A newer reading has more history.
  required final DateTime readAt,
  required final QuotaTranslate translate,
  required final Future<QuotaHistory> Function(QuotaForecast forecast)
  loadHistory,
}) extends StatefulWidget {
  @override
  State<_ForecastLine> createState() => _ForecastLineState();
}

class _ForecastLineState extends State<_ForecastLine> {
  var _open = false;
  Future<QuotaHistory>? _history;

  @override
  void didUpdateWidget(_ForecastLine oldWidget) {
    super.didUpdateWidget(oldWidget);
    // The chart already shown stays until the new one is read.
    if (_open && oldWidget.readAt != widget.readAt) {
      _history = widget.loadHistory(widget.forecast);
    }
  }

  void _toggle(QuotaForecast forecast) {
    setState(() {
      _open = !_open;
      _history = _open ? widget.loadHistory(forecast) : null;
    });
  }

  @override
  Widget build(BuildContext context) {
    final forecast = widget.forecast;
    final translate = widget.translate;
    final small = Theme.of(context).textTheme.bodySmall
        ?.copyWith(color: AleraTokens.foregroundMuted);
    final faint = small?.copyWith(color: AleraTokens.foregroundFaint);
    return Column(
      crossAxisAlignment: .stretch,
      children: <Widget>[
        Semantics(
          button: true,
          expanded: _open,
          child: InkWell(
            onTap: () => _toggle(forecast),
            child: ConstrainedBox(
              constraints: const BoxConstraints(
                minHeight: AleraTokens.minTapTarget,
              ),
              child: Row(
                children: <Widget>[
                  Expanded(
                    child: Text(
                      quotaForecastLine(
                        translate,
                        forecast,
                        named: widget.named,
                      ),
                      style: forecast.isWarning
                          ? small?.copyWith(color: AleraTokens.warning)
                          : small,
                    ),
                  ),
                  Icon(
                    _open ? Icons.expand_less : Icons.expand_more,
                    color: AleraTokens.foregroundFaint,
                  ),
                ],
              ),
            ),
          ),
        ),
        if (_open) ...<Widget>[
          Text(
            '${translate('Estimate')} · ${forecast.periodLabel}',
            style: faint,
          ),
          for (final line in quotaForecastDetails(translate, forecast))
            Text(line, style: small),
          if (_history case final history?)
            FutureBuilder<QuotaHistory>(
              future: history,
              builder: (context, result) {
                final data = result.data;
                if (data != null && data.points.isNotEmpty) {
                  return QuotaForecastChart(
                    history: data,
                    translate: translate,
                  );
                }
                return Text(
                  translate(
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
    );
  }
}
