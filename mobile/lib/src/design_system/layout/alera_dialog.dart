import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_management_ui/alera_shared_surfaces.dart'
    show AleraDialogSurface;
import 'package:flutter/material.dart';

/// Base modal scaffold with Alera's surface, inset padding, radius and subtle
/// border. Optionally constrains the content via [maxWidth] / [maxHeight].
class const AleraDialog({
  super.key,
  required final Widget child,
  final double? maxWidth,
  final double? maxHeight,
  final Color? backgroundColor,
  final EdgeInsets? insetPadding,
  final double? elevation,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return AleraDialogSurface(
      maxWidth: maxWidth,
      maxHeight: maxHeight,
      backgroundColor: backgroundColor ?? AleraTokens.surface,
      insetPadding:
          insetPadding ??
          const EdgeInsets.symmetric(
            horizontal: AleraTokens.space32,
            vertical: AleraTokens.space32,
          ),
      borderRadius: AleraTokens.radiusXl,
      borderColor: AleraTokens.borderSubtle,
      elevation: elevation,
      child: child,
    );
  }
}
