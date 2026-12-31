import 'package:flutter/material.dart';

/// Draws a single-line badge with the calling surface's design tokens.
class const AleraBadgeSurface({
  super.key,
  required final String label,
  required final EdgeInsets padding,
  required final Color backgroundColor,
  required final Color foregroundColor,
  required final double borderRadius,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Container(
      padding: padding,
      decoration: BoxDecoration(
        color: backgroundColor,
        borderRadius: BorderRadius.circular(borderRadius),
      ),
      child: Text(
        label,
        maxLines: 1,
        overflow: .ellipsis,
        style: Theme.of(
          context,
        ).textTheme.labelSmall?.copyWith(color: foregroundColor),
      ),
    );
  }
}
