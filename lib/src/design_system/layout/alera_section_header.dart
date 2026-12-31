import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera_management_ui/alera_shared_surfaces.dart'
    show AleraSectionHeaderSurface;
import 'package:flutter/material.dart';

/// Uppercase, low-emphasis label that introduces a group of rows in sidebars
/// and popovers. Supports an optional [leadingIcon] and a [trailing] action.
class const AleraSectionHeader({
  super.key,
  required final String label,
  final IconData? leadingIcon,
  final Widget? trailing,
  final EdgeInsetsGeometry? padding,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return AleraSectionHeaderSurface(
      label: context.tr(label),
      leadingIcon: leadingIcon,
      trailing: trailing,
      padding:
          padding ??
          const EdgeInsets.only(
            left: AleraTokens.space12,
            right: AleraTokens.space8,
            top: AleraTokens.space8,
            bottom: AleraTokens.space4,
          ),
      iconSize: AleraTokens.iconSm,
      iconGap: AleraTokens.space6,
      foregroundColor: AleraTokens.foregroundFaint,
      letterSpacing: 0.6,
      fontWeight: .w600,
    );
  }
}
