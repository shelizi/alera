import 'package:flutter/material.dart';

/// Draws a circular status mark with the calling surface's colors.
class const AleraStatusDotSurface({
  super.key,
  required final bool active,
  required final Color activeColor,
  required final Color inactiveColor,
  required final double size,
  final Color? color,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Container(
      width: size,
      height: size,
      decoration: BoxDecoration(
        color: color ?? (active ? activeColor : inactiveColor),
        shape: .circle,
      ),
    );
  }
}
