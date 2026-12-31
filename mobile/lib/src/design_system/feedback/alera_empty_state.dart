import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_management_ui/alera_shared_surfaces.dart'
    show AleraEmptyStateSurface;
import 'package:flutter/material.dart';

/// Centered, low-emphasis placeholder shown when a list or search yields no
/// results. Optionally renders a leading [icon] and a trailing [action].
class const AleraEmptyState({
  super.key,
  final String? title,
  required final String message,
  final IconData? icon,
  final Widget? action,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return AleraEmptyStateSurface(
      title: title,
      message: message,
      icon: icon,
      action: action,
      maxWidth: AleraTokens.emptyStateMaxWidth,
      padding: const EdgeInsets.all(AleraTokens.space24),
      iconSize: 28,
      iconColor: AleraTokens.foregroundFaint,
      iconSpacing: AleraTokens.space12,
      titleSpacing: AleraTokens.space8,
      actionSpacing: AleraTokens.space16,
      messageColor: AleraTokens.foregroundMuted,
    );
  }
}
