import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera_management_ui/alera_shared_surfaces.dart'
    show AleraBadgeSurface;
import 'package:flutter/material.dart';

/// Small pill label used to tag a row (e.g. the "primary" workspace marker).
/// Defaults to the neutral accent-subtle fill; pass [color]/[foregroundColor]
/// for status-flavored badges.
class const AleraBadge({
  super.key,
  required final String label,
  final Color? color,
  final Color? foregroundColor,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return AleraBadgeSurface(
      label: label,
      padding: const EdgeInsets.symmetric(
        horizontal: AleraTokens.space6,
        vertical: AleraTokens.space2,
      ),
      backgroundColor: color ?? AleraTokens.accentSubtle,
      foregroundColor: foregroundColor ?? AleraTokens.foregroundMuted,
      borderRadius: AleraTokens.radiusPill,
    );
  }
}
