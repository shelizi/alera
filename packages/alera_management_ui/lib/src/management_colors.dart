import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

/// The colors that carry a meaning in a chat. The primary color of Alera is a
/// gray, so nothing here may come from it. The desktop app checks them against
/// its tokens.
abstract final class ManagementColors {
  static const link = Color(0xFF8BB5ED);
  static const working = Color(0xFF60A5FA);
  static const waiting = Color(0xFFF59E0B);
  static const onWaiting = Color(0xFF101010);
  static const done = Color(0xFF22C55E);
}

/// How [state] is marked wherever a worker appears.
Color managementAssignmentTint(
  ColorScheme colors,
  ManagementAssignmentState? state,
) => switch (state) {
  ManagementAssignmentState.failed ||
  ManagementAssignmentState.lost ||
  ManagementAssignmentState.uncertain => colors.error,
  ManagementAssignmentState.needsInput ||
  ManagementAssignmentState.reported => ManagementColors.waiting,
  ManagementAssignmentState.accepted => ManagementColors.done,
  _ => colors.onSurfaceVariant,
};
