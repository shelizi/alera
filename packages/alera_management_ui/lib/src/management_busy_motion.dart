import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';

/// Moves everything that shows work in one step, about 16 times a second. A
/// ticker would draw a frame for each refresh of the screen for as long as an
/// Agent works, which costs much more and looks the same.
class ManagementBusyPulse extends ChangeNotifier {
  ManagementBusyPulse._();
  static final instance = ManagementBusyPulse._();
  static const step = Duration(milliseconds: 60);

  Timer? _timer;
  int _steps = 0;

  /// How far a movement that takes [duration] is, from 0 to 1.
  double at(Duration duration) =>
      _steps *
      step.inMilliseconds %
      duration.inMilliseconds /
      duration.inMilliseconds;

  @override
  void addListener(VoidCallback listener) {
    super.addListener(listener);
    _timer ??= Timer.periodic(step, (_) {
      _steps++;
      notifyListeners();
    });
  }

  @override
  void removeListener(VoidCallback listener) {
    super.removeListener(listener);
    if (hasListeners) return;
    _timer?.cancel();
    _timer = null;
  }
}

/// Null where nothing may move: hidden, or the system asks for less motion.
ManagementBusyPulse? managementBusyPulse(BuildContext context) =>
    TickerMode.valuesOf(context).enabled &&
        !MediaQuery.disableAnimationsOf(context)
    ? ManagementBusyPulse.instance
    : null;

class ManagementBusySpinner extends StatelessWidget {
  const ManagementBusySpinner({super.key, required this.color, this.size = 14});
  final Color color;
  final double size;

  @override
  Widget build(BuildContext context) => RepaintBoundary(
    child: CustomPaint(
      size: Size.square(size),
      painter: _SpinnerPainter(color, managementBusyPulse(context)),
    ),
  );
}

class _SpinnerPainter extends CustomPainter {
  _SpinnerPainter(this.color, this.pulse) : super(repaint: pulse);
  final Color color;
  final ManagementBusyPulse? pulse;

  @override
  void paint(Canvas canvas, Size size) {
    final brush = Paint()
      ..style = PaintingStyle.stroke
      ..strokeCap = StrokeCap.round
      ..strokeWidth = 2;
    final ring = (Offset.zero & size).deflate(1);
    canvas.drawArc(
      ring,
      0,
      2 * math.pi,
      false,
      brush..color = color.withValues(alpha: 0.25),
    );
    final turn = pulse?.at(const Duration(milliseconds: 1080)) ?? 0;
    canvas.drawArc(
      ring,
      (turn * 2 - 0.5) * math.pi,
      0.6 * math.pi,
      false,
      brush..color = color,
    );
  }

  @override
  bool shouldRepaint(_SpinnerPainter old) =>
      old.color != color || old.pulse != pulse;
}

/// Three dots that rise one after the other, as while someone writes.
class ManagementBusyDots extends StatelessWidget {
  const ManagementBusyDots({super.key, required this.color});
  final Color color;

  @override
  Widget build(BuildContext context) => RepaintBoundary(
    child: CustomPaint(
      size: const Size(19, 12),
      painter: _DotsPainter(color, managementBusyPulse(context)),
    ),
  );
}

class _DotsPainter extends CustomPainter {
  _DotsPainter(this.color, this.pulse) : super(repaint: pulse);
  final Color color;
  final ManagementBusyPulse? pulse;

  @override
  void paint(Canvas canvas, Size size) {
    final time = pulse?.at(const Duration(milliseconds: 1200));
    for (var dot = 0; dot < 3; dot++) {
      // Up and down in the first half, still in the second.
      final own = time == null ? 0.0 : (time - dot * 0.14) % 1;
      final rise = own < 0.5 ? math.sin(own * 2 * math.pi) : 0.0;
      canvas.drawCircle(
        Offset(2.5 + dot * 7, size.height / 2 + 1.5 - rise * 3.5),
        2.2,
        Paint()
          ..color = color.withValues(
            alpha: time == null ? 1 : 0.45 + rise * 0.55,
          ),
      );
    }
  }

  @override
  bool shouldRepaint(_DotsPainter old) =>
      old.color != color || old.pulse != pulse;
}

/// The ground of what is being worked on, with a light that runs along its
/// lower edge. While it only waits for the user, nothing moves.
class ManagementBusyGround extends StatelessWidget {
  const ManagementBusyGround({
    super.key,
    required this.color,
    required this.moves,
    required this.child,
  });
  final Color color;
  final bool moves;
  final Widget child;

  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(
      color: color.withValues(alpha: 0.12),
      border: Border.all(color: color.withValues(alpha: 0.32)),
      borderRadius: BorderRadius.circular(8),
    ),
    child: Stack(
      children: [
        child,
        if (moves)
          Positioned(
            left: 8,
            right: 8,
            bottom: 0,
            height: 2,
            child: IgnorePointer(
              child: RepaintBoundary(
                child: CustomPaint(
                  painter: _LightPainter(color, managementBusyPulse(context)),
                ),
              ),
            ),
          ),
      ],
    ),
  );
}

class _LightPainter extends CustomPainter {
  _LightPainter(this.color, this.pulse) : super(repaint: pulse);
  final Color color;
  final ManagementBusyPulse? pulse;

  @override
  void paint(Canvas canvas, Size size) {
    final time = pulse?.at(const Duration(milliseconds: 1800));
    if (time == null) return;
    final width = math.max(size.width * 0.35, 40);
    final light = Rect.fromLTWH(
      time * (size.width + width) - width,
      0,
      width.toDouble(),
      size.height,
    );
    canvas
      ..clipRect(Offset.zero & size)
      ..drawRect(
        light,
        Paint()
          ..shader = LinearGradient(
            colors: [
              color.withValues(alpha: 0),
              color,
              color.withValues(alpha: 0),
            ],
          ).createShader(light),
      );
  }

  @override
  bool shouldRepaint(_LightPainter old) =>
      old.color != color || old.pulse != pulse;
}
