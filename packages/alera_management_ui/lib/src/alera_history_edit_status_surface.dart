import 'package:flutter/material.dart';

/// Draws a correction status after the caller localizes its messages.
class const AleraHistoryEditStatusSurface({
  super.key,
  required final String phase,
  required final String message,
  required final String retryLabel,
  final String? error,
  final VoidCallback? onRetry,
  required final EdgeInsets padding,
  required final Color errorColor,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    if (phase == 'completed') return const SizedBox.shrink();
    return Padding(
      padding: padding,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Text(message, style: Theme.of(context).textTheme.bodySmall),
          if (error != null)
            Text(
              error!,
              style: Theme.of(
                context,
              ).textTheme.bodySmall?.copyWith(color: errorColor),
            ),
          if (onRetry != null &&
              (phase == 'rolledBack' ||
                  phase == 'resendFailed' ||
                  phase == 'uncertain'))
            TextButton(onPressed: onRetry, child: Text(retryLabel)),
        ],
      ),
    );
  }
}
