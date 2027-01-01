import 'package:alera_mobile/src/features/quotas/presentation/quota_forecast_words.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/quotas/domain/quota_forecast.dart';
import 'package:flutter/material.dart';

const double _chartHeight = 64;

/// What was left over the week, beside the line of even use where the quota
/// has a fixed reset.
class const QuotaForecastChart({
  super.key,
  required final QuotaHistory history,
  required final QuotaTranslate translate,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final style = AleraTokens.monoStyle.copyWith(
      fontSize: 9,
      color: AleraTokens.foregroundFaint,
    );
    final resetsAt = history.resetsAt;
    final legend = history.evenUse
        ? '${translate('Remaining')} · ${translate('Even Use')}'
        : translate('Remaining');
    return Column(
      crossAxisAlignment: .stretch,
      children: <Widget>[
        const SizedBox(height: AleraTokens.space4),
        Text(legend, style: style),
        SizedBox(
          height: _chartHeight,
          child: CustomPaint(
            size: const Size(double.infinity, _chartHeight),
            painter: _HistoryPainter(history),
          ),
        ),
        Row(
          children: <Widget>[
            Flexible(
              child: Text(
                quotaForecastDate(history.from),
                style: style,
                overflow: .ellipsis,
              ),
            ),
            const SizedBox(width: AleraTokens.space8),
            Expanded(
              child: Text(
                resetsAt == null
                    ? translate('Now')
                    : translate('Resets {date}', <String, Object?>{
                        'date': quotaForecastDate(resetsAt),
                      }),
                style: style,
                textAlign: TextAlign.end,
                overflow: .ellipsis,
              ),
            ),
          ],
        ),
      ],
    );
  }
}

class const _HistoryPainter(final QuotaHistory history) extends CustomPainter {
  @override
  void paint(Canvas canvas, Size size) {
    final span = history.to.difference(history.from).inMilliseconds;
    Offset at(double x, double left) =>
        Offset(x * (size.width - 1), 1 + (1 - left) * (size.height - 2));
    Paint stroke(Color color) => Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1;
    canvas.drawLine(at(0, 0), at(1, 0), stroke(AleraTokens.border));
    if (history.resetsAt != null) {
      canvas.drawLine(at(1, 0), at(1, 1), stroke(AleraTokens.border));
    }
    if (history.evenUse) {
      canvas.drawLine(at(0, 1), at(1, 0), stroke(AleraTokens.foregroundFaint));
    }
    if (span <= 0 || history.points.length < 2) return;
    final path = Path();
    for (final (index, point) in history.points.indexed) {
      final offset = at(
        (point.at.difference(history.from).inMilliseconds / span).clamp(0, 1),
        (point.remainingPercent / 100).clamp(0, 1),
      );
      index == 0
          ? path.moveTo(offset.dx, offset.dy)
          : path.lineTo(offset.dx, offset.dy);
    }
    canvas.drawPath(path, stroke(AleraTokens.success));
  }

  @override
  bool shouldRepaint(_HistoryPainter oldDelegate) =>
      oldDelegate.history != history;
}
