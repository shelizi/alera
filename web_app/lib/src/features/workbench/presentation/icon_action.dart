import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:flutter/material.dart';

/// The small square icon button of the workbench's headers and rows.
class const IconAction({
  super.key,
  required final String tooltip,
  required final IconData icon,
  required final VoidCallback? onPressed,
  final bool selected = false,
  final double size = AleraTokens.space32,
  final double iconSize = AleraTokens.space16,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => SizedBox.square(
    dimension: size,
    child: IconButton(
      tooltip: context.tr(tooltip),
      padding: EdgeInsets.zero,
      isSelected: selected,
      style: IconButton.styleFrom(
        tapTargetSize: .shrinkWrap,
        foregroundColor: selected
            ? AleraTokens.foreground
            : AleraTokens.foregroundMuted,
        disabledForegroundColor: AleraTokens.foregroundFaint,
        backgroundColor: selected ? AleraTokens.surfaceElevated : null,
        shape: RoundedRectangleBorder(
          borderRadius: .circular(AleraTokens.radiusMd),
        ),
      ),
      onPressed: onPressed,
      icon: Icon(icon, size: iconSize),
    ),
  );
}
