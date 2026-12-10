import 'package:alera_mobile/src/features/workbench/application/mobile_git_graph.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

/// One row of a shared lane coordinate system. All rows use the same
/// horizontal viewport so panning never changes the underlying graph.
class MobileGitGraphGutter extends StatelessWidget {
  const MobileGitGraphGutter({
    super.key,
    required this.row,
    required this.firstLane,
    required this.visibleLanes,
    this.spacing = laneWidth,
  });

  static const laneWidth = 12.0;
  final MobileGitGraphRow row;
  final int firstLane;
  final int visibleLanes;
  final double spacing;

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    return Semantics(
      label: row.merge ? 'Merge commit' : 'Commit graph node',
      child: CustomPaint(
        painter: _GitGraphPainter(
          row: row,
          firstLane: firstLane,
          visibleLanes: visibleLanes,
          spacing: spacing,
          palette: [
            colors.primary,
            colors.tertiary,
            colors.secondary,
            colors.error,
            const Color(0xff8299ef),
            const Color(0xffc48c50),
          ],
          surface: colors.surface,
        ),
      ),
    );
  }
}

class const _GitGraphPainter({
  required final MobileGitGraphRow row,
  required final int firstLane,
  required final int visibleLanes,
  required final double spacing,
  required final List<Color> palette,
  required final Color surface,
}) extends CustomPainter {
  @override
  void paint(Canvas canvas, Size size) {
    if (size.isEmpty) return;
    canvas.save();
    canvas.clipRect(Offset.zero & size);
    double x(int lane) => (lane - firstLane + 0.5) * spacing;
    Color color(int index) => palette[index % palette.length];

    final linePaint = Paint()
      ..strokeWidth = spacing < 8 ? 1.0 : 1.7
      ..strokeCap = StrokeCap.round
      ..style = PaintingStyle.stroke;
    row.visitVisibleSegments(firstLane, visibleLanes, (
      fromLane,
      toLane,
      fromY,
      toY,
      colorIndex,
    ) {
      final start = Offset(x(fromLane), size.height * fromY);
      final end = Offset(x(toLane), size.height * toY);
      final paint = linePaint..color = color(colorIndex);
      if (fromLane == toLane) {
        canvas.drawLine(start, end, paint);
      } else {
        final midY = start.dy + (end.dy - start.dy) * 0.55;
        final path = Path()
          ..moveTo(start.dx, start.dy)
          ..cubicTo(start.dx, midY, end.dx, midY, end.dx, end.dy);
        canvas.drawPath(path, paint);
      }
    });

    final center = Offset(x(row.lane), size.height / 2);
    if (row.lane >= firstLane && row.lane < firstLane + visibleLanes) {
      final radius = (spacing * .28).clamp(1.4, 4.0);
      canvas.drawCircle(center, radius + .9, Paint()..color = surface);
      canvas.drawCircle(center, radius, Paint()..color = color(row.colorIndex));
      if (row.merge) {
        canvas.drawCircle(
          center,
          radius + 1.0,
          Paint()
            ..color = color(row.colorIndex)
            ..style = PaintingStyle.stroke
            ..strokeWidth = 1.2,
        );
      }
    } else {
      // The visible window must not masquerade as the entire topology.
      final left = row.lane < firstLane;
      final edge = left ? 1.5 : size.width - 1.5;
      final inward = edge + (left ? 4.0 : -4.0);
      final path = Path()
        ..moveTo(edge, center.dy)
        ..lineTo(inward, center.dy - 3)
        ..lineTo(inward, center.dy + 3)
        ..close();
      canvas.drawPath(path, Paint()..color = color(row.colorIndex));
    }
    canvas.restore();
  }

  @override
  bool shouldRepaint(covariant _GitGraphPainter oldDelegate) =>
      oldDelegate.row != row ||
      oldDelegate.firstLane != firstLane ||
      oldDelegate.visibleLanes != visibleLanes ||
      oldDelegate.spacing != spacing ||
      oldDelegate.surface != surface ||
      !listEquals(oldDelegate.palette, palette);
}
