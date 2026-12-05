import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

/// Horizontal touch navigation, separate from the system/app edge gesture.
/// Direction is evaluated at release so a reversed drag does not switch tabs.
class WorkspaceTabSwipeRegion extends StatefulWidget {
  const WorkspaceTabSwipeRegion({
    super.key,
    required this.child,
    required this.onSwitch,
    this.canStart,
    this.enabled = true,
  });

  final Widget child;
  final ValueChanged<int> onSwitch;
  final bool Function()? canStart;
  final bool enabled;

  @override
  State<WorkspaceTabSwipeRegion> createState() =>
      _WorkspaceTabSwipeRegionState();
}

class _WorkspaceTabSwipeRegionState extends State<WorkspaceTabSwipeRegion> {
  double _distance = 0;
  bool _active = false;

  bool _allowed(Offset position) {
    if (!widget.enabled ||
        widget.canStart?.call() == false ||
        ModalRoute.of(context)?.isCurrent == false) {
      return false;
    }
    final media = MediaQuery.of(context);
    // Reserve both edges for system or application Back, never tab switching.
    final left = media.systemGestureInsets.left.clamp(28.0, double.infinity);
    final right = media.systemGestureInsets.right.clamp(28.0, double.infinity);
    return position.dx > left && position.dx < media.size.width - right;
  }

  void _cancel() {
    _distance = 0;
    _active = false;
  }

  @override
  Widget build(BuildContext context) => RawGestureDetector(
    behavior: HitTestBehavior.opaque,
    gestures: {
      _TabDragRecognizer:
          GestureRecognizerFactoryWithHandlers<_TabDragRecognizer>(
            () => _TabDragRecognizer(),
            (recognizer) {
              recognizer.allowed = _allowed;
              recognizer
                ..dragStartBehavior = DragStartBehavior.down
                ..onDown = (_) {
                  _distance = 0;
                  _active = true;
                }
                ..onUpdate = (details) {
                  if (_active) _distance += details.delta.dx;
                }
                ..onCancel = _cancel
                ..onEnd = (details) {
                  final distance = _distance;
                  final velocity = details.primaryVelocity ?? 0;
                  final commit =
                      _active &&
                      widget.enabled &&
                      widget.canStart?.call() != false &&
                      ModalRoute.of(context)?.isCurrent != false &&
                      (distance.abs() >= 72 ||
                          (distance.abs() >= 36 &&
                              distance * velocity > 0 &&
                              velocity.abs() >= 700));
                  _cancel();
                  if (commit) widget.onSwitch(distance < 0 ? 1 : -1);
                };
            },
          ),
    },
    child: widget.child,
  );
}

class _TabDragRecognizer extends HorizontalDragGestureRecognizer {
  _TabDragRecognizer()
    : super(supportedDevices: const {PointerDeviceKind.touch});

  bool Function(Offset position)? allowed;

  @override
  bool isPointerAllowed(PointerEvent event) =>
      (allowed?.call(event.position) ?? false) && super.isPointerAllowed(event);
}
