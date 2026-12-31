import 'package:flutter/material.dart';

import 'management_localizations.dart';

/// One round button: Send, or Stop while a turn runs and nothing is written.
class ManagementSendButton extends StatelessWidget {
  const ManagementSendButton({
    super.key,
    required this.stops,
    required this.touch,
    required this.onPressed,
    this.sendTooltip,
  });
  final bool stops;
  final bool touch;

  /// Null where neither is possible.
  final VoidCallback? onPressed;

  /// Already translated. Null for the usual one.
  final String? sendTooltip;

  @override
  Widget build(BuildContext context) {
    final size = touch ? 40.0 : 32.0;
    final colors = Theme.of(context).colorScheme;
    return IconButton.filled(
      tooltip: stops
          ? managementText(context, 'Cancel turn')
          : sendTooltip ?? managementText(context, 'Send'),
      style: IconButton.styleFrom(
        fixedSize: Size.square(size),
        minimumSize: Size.square(size),
        padding: EdgeInsets.zero,
        // The circle stays its size, the finger gets more around it.
        tapTargetSize: touch
            ? MaterialTapTargetSize.padded
            : MaterialTapTargetSize.shrinkWrap,
        backgroundColor: colors.onSurface,
        foregroundColor: colors.surface,
      ),
      iconSize: 16,
      onPressed: onPressed,
      icon: Icon(stops ? Icons.stop : Icons.arrow_upward),
    );
  }
}
