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
  static const onBright = Color(0xFF101010);
  static const mine = Color(0xFF60A5FA);
  static const answer = Color(0xFFA78BFA);
  static const report = Color(0xFF2DD4BF);
  static const progress = Color(0xFF94A3B8);

  /// Behind marked words. The gray of the theme is hard to read on the grounds
  /// of the entries. A ground that a text has of its own is painted above it,
  /// so that has to let it through.
  static const selection = Color(0x993B82F6);

  /// Behind words of code within a line.
  static Color code(ColorScheme colors) =>
      colors.onSurface.withValues(alpha: 0.08);
}

/// What an entry of the group chat is to the reader, which its look tells.
enum ManagementEntryKind {
  /// Written by the user.
  mine,

  /// A Bot speaks to the user.
  answer,

  /// What an Agent brought back at the end of a turn.
  report,

  /// What an Agent says while it still works. Not a result.
  progress,

  /// An Agent waits for the user.
  waiting,

  /// The work of an Agent went wrong.
  problem,

  /// Something in passing: a start, or a Bot that writes to an Agent.
  passing;

  factory ManagementEntryKind.of(ManagementRoomMessage message) =>
      switch (message.author) {
        ManagementRoomAuthor.user => mine,
        // A question already has a card of its own.
        _ when message.question != null => passing,
        // Work stands still until the user or the next day changes it.
        _ when message.wakes != null => waiting,
        ManagementRoomAuthor.bot => message.target == null ? answer : passing,
        _ => switch (message.event) {
          ManagementAssignmentState.reported => report,
          ManagementAssignmentState.needsInput => waiting,
          ManagementAssignmentState.failed ||
          ManagementAssignmentState.lost ||
          ManagementAssignmentState.uncertain => problem,
          null when message.author == ManagementRoomAuthor.worker => progress,
          _ => passing,
        },
      };

  /// As high with and without buttons, so an answer that becomes a message
  /// stays where it is.
  static BoxConstraints heading(bool touch) =>
      BoxConstraints(minHeight: touch ? 40 : 24);

  /// A message that shows as one line.
  static BoxConstraints line(bool touch) =>
      BoxConstraints(minHeight: touch ? 32 : 24);

  /// Inside of [decoration].
  static EdgeInsets padding(bool touch) => touch
      // The buttons of the heading bring their own room above the words.
      ? const EdgeInsets.fromLTRB(8, 2, 8, 6)
      : const EdgeInsets.fromLTRB(10, 8, 10, 8);

  Color? tint(ColorScheme colors) => switch (this) {
    mine => ManagementColors.mine,
    answer => ManagementColors.answer,
    report => ManagementColors.report,
    progress => ManagementColors.progress,
    waiting => ManagementColors.waiting,
    problem => colors.error,
    passing => null,
  };

  /// The ground and the edge. Results of an Agent also have a thick edge at the
  /// left, so the kinds differ without their colors.
  BoxDecoration? decoration(ColorScheme colors, {bool marked = false}) {
    final color = tint(colors);
    if (color == null) return null;
    final edge = color.withValues(alpha: marked ? 0.9 : 0.32);
    final side = BorderSide(color: edge);
    final work = this != mine && this != answer && this != progress;
    return BoxDecoration(
      color: color.withValues(alpha: marked ? 0.24 : 0.12),
      borderRadius: BorderRadius.circular(work ? 6 : 14),
      border: Border(
        left: work ? side.copyWith(width: 4) : side,
        top: side,
        right: side,
        bottom: side,
      ),
    );
  }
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
