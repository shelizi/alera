import 'dart:math' as math;

import 'package:flutter/material.dart';

import 'management_folded_text.dart';
import 'management_transcript_line.dart';

/// How high the chat is, which says how much of it one card may take.
class ManagementChatHeight extends InheritedWidget {
  const ManagementChatHeight({
    super.key,
    required this.height,
    required super.child,
  });
  final double height;

  static Widget measure(Widget child) => LayoutBuilder(
    builder: (_, chat) =>
        ManagementChatHeight(height: chat.maxHeight, child: child),
  );

  static double of(BuildContext context) => switch (context
      .dependOnInheritedWidgetOfExactType<ManagementChatHeight>()
      ?.height) {
    final height? when height.isFinite => height,
    _ => MediaQuery.sizeOf(context).height,
  };

  @override
  bool updateShouldNotify(ManagementChatHeight old) => height != old.height;
}

/// The frame of everything the group chat asks or shows apart from plain
/// words, so all of it looks the same.
class ManagementRoomCard extends StatelessWidget {
  const ManagementRoomCard({super.key, required this.child, this.tint});
  final Widget child;

  /// Set once it is settled, so it differs from what still waits.
  final Color? tint;

  @override
  Widget build(BuildContext context) => Container(
    margin: const EdgeInsets.only(left: 20, top: 4),
    padding: const EdgeInsets.all(12),
    constraints: const BoxConstraints(maxWidth: 560),
    decoration: BoxDecoration(
      borderRadius: BorderRadius.circular(10),
      color: tint?.withValues(alpha: 0.06),
      border: Border.all(
        color:
            tint?.withValues(alpha: 0.4) ??
            Theme.of(context).colorScheme.outlineVariant,
      ),
    ),
    child: child,
  );
}

/// What the user decides, whichever buttons are below it.
TextStyle managementRoomCardTitle(BuildContext context) =>
    managementBody(context).copyWith(fontWeight: FontWeight.w600);

/// What helps to decide: the explanation of a Bot, or what an answer changes.
class ManagementRoomCardNote extends StatelessWidget {
  const ManagementRoomCardNote(this.text, {super.key, this.touch = false});
  final String text;
  final bool touch;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final style = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    // A computer shows it in full unless it is very long for its chat.
    var lines = 4;
    if (!touch) {
      final line =
          MediaQuery.textScalerOf(context).scale(style?.fontSize ?? 12) *
          (style?.height ?? 1.4);
      lines = math.max(8, (ManagementChatHeight.of(context) * 0.4) ~/ line);
    }
    return Padding(
      padding: const EdgeInsets.only(bottom: 8),
      child: ManagementFoldedText(
        text,
        style: style,
        lines: lines,
        slack: touch ? 0 : lines ~/ 4,
        arrow: !touch,
        touch: touch,
      ),
    );
  }
}
