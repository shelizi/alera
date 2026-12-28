import 'package:flutter/material.dart';
import 'package:flutter/foundation.dart';

/// Whether the browser runs on a phone or tablet, where nothing can hover and
/// a finger has to scroll what a mouse would drag.
bool get isTouchDevice => switch (defaultTargetPlatform) {
  .android || .iOS => true,
  _ => false,
};

/// Whether the workbench shows one thing at a time: in a narrow window, and on
/// a phone in either orientation.
bool isPhoneSized(Size window) =>
    window.width < _phoneWidth ||
    isTouchDevice && window.shortestSide < _phoneWidth;

const _phoneWidth = 600.0;

/// Opens the context menu of [child] by holding it. The right click that does
/// so with a mouse stays with the child.
class const HoldForMenu({
  super.key,
  required final ValueChanged<Offset>? onMenu,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => !isTouchDevice || onMenu == null
      ? child
      : GestureDetector(
          onLongPressStart: (hold) => onMenu!(hold.globalPosition),
          child: child,
        );
}
