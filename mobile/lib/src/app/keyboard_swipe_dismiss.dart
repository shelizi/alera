import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

/// Hides the keyboard of an iPhone when a finger slides from the page down
/// into it, as in Messages. Android has Back for this and iOS has no key for
/// it, so the keyboard would stay over a chat or a terminal.
///
/// It only watches the touch, so scrolling, taps and swipes keep working.
class AleraKeyboardSwipeDismiss extends StatefulWidget {
  const AleraKeyboardSwipeDismiss({super.key, required this.child});

  final Widget child;

  @override
  State<AleraKeyboardSwipeDismiss> createState() =>
      _AleraKeyboardSwipeDismissState();
}

class _AleraKeyboardSwipeDismissState extends State<AleraKeyboardSwipeDismiss> {
  /// A touch this close to the keyboard may move a text selection handle.
  static const _handleArea = 72.0;
  static const _depth = 8.0;

  PointerDownEvent? _down;
  bool _sliding = false;
  int _touches = 0;

  double? _keyboardTop() {
    final media = MediaQuery.of(context);
    return media.viewInsets.bottom > 0
        ? media.size.height - media.viewInsets.bottom
        : null;
  }

  void _start(PointerDownEvent event) {
    if (event.kind != PointerDeviceKind.touch) return;
    _touches++;
    _down = null;
    _sliding = false;
    final top = _keyboardTop();
    if (_touches == 1 &&
        top != null &&
        event.position.dy <= top - _handleArea) {
      _down = event;
    }
  }

  void _move(PointerMoveEvent event) {
    final down = _down;
    if (down == null || event.pointer != down.pointer) return;
    if (!_sliding) {
      final moved = event.position - down.position;
      if (moved.distance <= kTouchSlop) return;
      // A held finger selects text, and a sideways one switches tabs.
      if (event.timeStamp - down.timeStamp >= kLongPressTimeout ||
          moved.dy <= moved.dx.abs()) {
        _down = null;
        return;
      }
      _sliding = true;
    }
    final top = _keyboardTop();
    if (top == null) {
      _down = null;
    } else if (event.position.dy >= top + _depth) {
      _down = null;
      FocusManager.instance.primaryFocus?.unfocus();
    }
  }

  void _end(PointerEvent event) {
    if (event.kind != PointerDeviceKind.touch) return;
    if (_touches > 0) _touches--;
    _down = null;
  }

  @override
  Widget build(BuildContext context) {
    if (Theme.of(context).platform != TargetPlatform.iOS) return widget.child;
    return Listener(
      behavior: HitTestBehavior.translucent,
      onPointerDown: _start,
      onPointerMove: _move,
      onPointerUp: _end,
      onPointerCancel: _end,
      child: widget.child,
    );
  }
}
