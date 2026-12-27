import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

/// Answers a message that is moved to the left with a finger. The sides of
/// the screen stay with the app, which goes back from there.
class ManagementSwipeToReply extends StatefulWidget {
  const ManagementSwipeToReply({
    super.key,
    required this.onReply,
    required this.child,
  });

  /// Null where nobody can be answered.
  final VoidCallback? onReply;
  final Widget child;

  /// How far a finger has to move.
  static const distance = 56.0;

  @override
  State<ManagementSwipeToReply> createState() => _ManagementSwipeToReplyState();
}

class _ManagementSwipeToReplyState extends State<ManagementSwipeToReply>
    with SingleTickerProviderStateMixin {
  static const _far = 72.0;
  late final AnimationController _shift = AnimationController(
    vsync: this,
    upperBound: _far,
    duration: const Duration(milliseconds: 150),
  );
  double _moved = 0;

  bool get _enough => _moved >= ManagementSwipeToReply.distance;

  void _update(DragUpdateDetails details) {
    final before = _enough;
    _moved -= details.delta.dx;
    if (_enough != before) unawaited(HapticFeedback.selectionClick());
    _shift.value = _moved.clamp(0, _far);
  }

  void _end({required bool answers}) {
    final reply = answers && _enough ? widget.onReply : null;
    _moved = 0;
    unawaited(_shift.animateBack(0, curve: Curves.easeOut));
    reply?.call();
  }

  @override
  void dispose() {
    _shift.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    if (widget.onReply == null) return widget.child;
    final colors = Theme.of(context).colorScheme;
    return RawGestureDetector(
      behavior: HitTestBehavior.translucent,
      // A screen reader uses the button and the menu.
      excludeFromSemantics: true,
      gestures: {
        _LeftDrag: GestureRecognizerFactoryWithHandlers<_LeftDrag>(
          _LeftDrag.new,
          (recognizer) => recognizer
            ..onStart = ((_) => _moved = 0)
            ..onUpdate = _update
            ..onEnd = ((_) => _end(answers: true))
            ..onStolen = (() => _end(answers: false)),
        ),
      },
      child: AnimatedBuilder(
        animation: _shift,
        child: widget.child,
        builder: (context, child) => Stack(
          alignment: AlignmentDirectional.centerEnd,
          children: [
            Transform.translate(offset: Offset(-_shift.value, 0), child: child),
            if (_shift.value > 0)
              PositionedDirectional(
                end: 16,
                child: Opacity(
                  opacity: (_shift.value / ManagementSwipeToReply.distance)
                      .clamp(0, 1),
                  child: Icon(
                    Icons.reply,
                    size: 20,
                    color: _shift.value >= ManagementSwipeToReply.distance
                        ? colors.onSurface
                        : colors.onSurfaceVariant,
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }
}

/// Only wins for a finger that moves to the left.
class _LeftDrag extends HorizontalDragGestureRecognizer {
  _LeftDrag() : super(supportedDevices: const {PointerDeviceKind.touch});

  /// The system took the touch over, for example to go back.
  VoidCallback? onStolen;

  @override
  bool hasSufficientGlobalDistanceToAccept(
    PointerDeviceKind pointerDeviceKind,
    double? deviceTouchSlop,
  ) =>
      globalDistanceMoved < 0 &&
      super.hasSufficientGlobalDistanceToAccept(
        pointerDeviceKind,
        deviceTouchSlop,
      );

  @override
  void handleEvent(PointerEvent event) {
    if (event is PointerCancelEvent) onStolen?.call();
    super.handleEvent(event);
  }
}
