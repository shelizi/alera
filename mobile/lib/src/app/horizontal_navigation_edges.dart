import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';

// Workspace routes own their right edge for the side panel. Weak route
// identity keeps this policy local; normal pages and modal sheets retain Back.
final _rightEdgeReservations = Expando<bool>();

void reserveMobileRightEdge(Route<dynamic>? route, bool reserved) {
  if (route != null) _rightEdgeReservations[route] = reserved;
}

bool mobileRightEdgeReserved(Route<dynamic>? route) =>
    route != null && _rightEdgeReservations[route] == true;

/// Reserve an application-owned strip just inside the system Back area too.
/// Some Android devices report nonzero system gesture insets even when a
/// horizontal touch is delivered to Flutter instead of handled by Android.
double mobileBackEdgeWidth(double viewportWidth, double systemInset) =>
    math.min(viewportWidth / 4, math.max(32.0, systemInset + 24.0));

/// Positive on the left, negative on the right, zero in the tab-swipe area.
int mobileBackEdgeDirection(MediaQueryData media, Offset position) {
  final width = media.size.width;
  if (position.dx <=
      mobileBackEdgeWidth(width, media.systemGestureInsets.left)) {
    return 1;
  }
  if (position.dx >=
      width - mobileBackEdgeWidth(width, media.systemGestureInsets.right)) {
    return -1;
  }
  return 0;
}

/// Both navigation gestures must abort when the platform steals a touch.
/// Flutter's drag recognizer can deliver onEnd, rather than onCancel, after
/// an accepted drag receives PointerCancelEvent. Clear navigation state
/// before forwarding that event, so neither route nor Tab can be committed.
class MobileNavigationDragRecognizer extends HorizontalDragGestureRecognizer {
  MobileNavigationDragRecognizer({super.debugOwner})
    : super(supportedDevices: const {PointerDeviceKind.touch});

  bool Function(Offset position)? allowed;
  VoidCallback? onPointerCancelled;

  @override
  bool isPointerAllowed(PointerEvent event) =>
      (allowed?.call(event.position) ?? false) && super.isPointerAllowed(event);

  @override
  void handleEvent(PointerEvent event) {
    if (event is PointerCancelEvent) onPointerCancelled?.call();
    super.handleEvent(event);
  }
}
