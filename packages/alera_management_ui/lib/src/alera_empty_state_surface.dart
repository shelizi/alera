import 'package:flutter/material.dart';

/// Lays out empty-state text and actions after the caller localizes its copy.
class const AleraEmptyStateSurface({
  super.key,
  final String? title,
  required final String message,
  final IconData? icon,
  final Widget? action,
  required final double maxWidth,
  required final EdgeInsets padding,
  required final double iconSize,
  required final Color iconColor,
  required final double iconSpacing,
  required final double titleSpacing,
  required final double actionSpacing,
  required final Color messageColor,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Center(
      child: ConstrainedBox(
        constraints: BoxConstraints(maxWidth: maxWidth),
        child: Padding(
          padding: padding,
          child: Column(
            mainAxisSize: .min,
            children: <Widget>[
              if (icon != null) ...<Widget>[
                Icon(icon, size: iconSize, color: iconColor),
                SizedBox(height: iconSpacing),
              ],
              if (title case final title? when title.trim().isNotEmpty) ...[
                Text(
                  title,
                  textAlign: .center,
                  style: theme.textTheme.titleMedium,
                ),
                SizedBox(height: titleSpacing),
              ],
              Text(
                message,
                textAlign: .center,
                style: theme.textTheme.bodyMedium?.copyWith(
                  color: messageColor,
                ),
              ),
              if (action != null) ...<Widget>[
                SizedBox(height: actionSpacing),
                action!,
              ],
            ],
          ),
        ),
      ),
    );
  }
}
