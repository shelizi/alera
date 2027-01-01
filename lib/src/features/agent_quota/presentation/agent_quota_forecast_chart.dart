import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/features/agent_quota/domain/agent_quota_forecast.dart';
import 'package:flutter/material.dart';

const double _chartHeight = 64;

/// A date and time as this computer writes them.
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

/// What was left of one limit, beside the line of even use where the quota
/// has a fixed reset.
class const AgentQuotaForecastChart({
  super.key,
  required final AgentQuotaHistory history,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final style = AleraTokens.monoStyle.copyWith(
      fontSize: 9,
      color: AleraTokens.foregroundFaint,
    );
    final resetsAt = history.resetsAt;
    final legend = history.evenUse
        ? '${context.tr('Remaining')} · ${context.tr('Even Use')}'
        : context.tr('Remaining');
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
            Text(quotaForecastDate(history.from), style: style),
            const SizedBox(width: AleraTokens.space8),
            Expanded(
              child: Text(
                resetsAt == null
                    ? context.tr('Now')
                    : context.trTemplate('Resets {date}', <String, String>{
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

class const _HistoryPainter(final AgentQuotaHistory history)
    extends CustomPainter {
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
