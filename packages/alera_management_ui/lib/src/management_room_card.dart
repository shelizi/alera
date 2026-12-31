import 'package:flutter/material.dart';

import 'management_folded_text.dart';
import 'management_transcript_line.dart';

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
    return Padding(
      padding: const EdgeInsets.only(bottom: 8),
      child: ManagementFoldedText(
        text,
        style: theme.textTheme.bodySmall?.copyWith(
          color: theme.colorScheme.onSurfaceVariant,
        ),
        touch: touch,
      ),
    );
  }
}
