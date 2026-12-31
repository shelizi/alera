import 'package:flutter/material.dart';

/// Lays out a section heading after the caller localizes its label.
class const AleraSectionHeaderSurface({
  super.key,
  required final String label,
  final IconData? leadingIcon,
  final Widget? trailing,
  required final EdgeInsetsGeometry padding,
  required final double iconSize,
  required final double iconGap,
  required final Color foregroundColor,
  required final double letterSpacing,
  required final FontWeight fontWeight,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Padding(
      padding: padding,
      child: Row(
        children: <Widget>[
          if (leadingIcon != null) ...<Widget>[
            Icon(leadingIcon, size: iconSize, color: foregroundColor),
            SizedBox(width: iconGap),
          ],
          Expanded(
            child: Text(
              label.toUpperCase(),
              style: theme.textTheme.labelSmall?.copyWith(
                color: foregroundColor,
                letterSpacing: letterSpacing,
                fontWeight: fontWeight,
              ),
            ),
          ),
          ?trailing,
        ],
      ),
    );
  }
}
