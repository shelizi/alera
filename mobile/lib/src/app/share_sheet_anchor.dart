import 'package:flutter/widgets.dart';

/// An iPad refuses to share without a place to point at: the middle of the
/// screen, for a share that no particular control began.
Rect? shareSheetAnchor() {
  final view = WidgetsBinding.instance.platformDispatcher.views.firstOrNull;
  if (view == null) return null;
  final size = view.physicalSize / view.devicePixelRatio;
  return Rect.fromCenter(center: size.center(Offset.zero), width: 1, height: 1);
}
