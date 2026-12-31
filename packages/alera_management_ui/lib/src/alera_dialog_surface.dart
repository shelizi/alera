import 'package:flutter/material.dart';

/// Draws the shared modal frame using the calling surface's design tokens.
class const AleraDialogSurface({
  super.key,
  required final Widget child,
  required final Color backgroundColor,
  required final EdgeInsets insetPadding,
  required final double borderRadius,
  required final Color borderColor,
  final double? maxWidth,
  final double? maxHeight,
  final double? elevation,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    var constrained = child;
    if (maxWidth != null || maxHeight != null) {
      constrained = ConstrainedBox(
        constraints: BoxConstraints(
          maxWidth: maxWidth ?? double.infinity,
          maxHeight: maxHeight ?? double.infinity,
        ),
        child: child,
      );
    }
    return Dialog(
      backgroundColor: backgroundColor,
      elevation: elevation,
      insetPadding: insetPadding,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(borderRadius),
        side: BorderSide(color: borderColor),
      ),
      child: constrained,
    );
  }
}
