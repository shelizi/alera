import 'package:flutter/material.dart';

import 'management_room_working.dart';

/// One kind on the status line of a phone: an icon and as few words as it
/// takes. [label] is the full name, which a screen reader and a long press get.
class ManagementRoomStatusItem extends StatelessWidget {
  const ManagementRoomStatusItem({
    super.key,
    required this.label,
    required this.selected,
    required this.onTap,
    required this.icon,
    required this.words,
    this.flexible = false,
    this.since,
  });
  final String label;
  final bool selected;
  final VoidCallback onTap;
  final Widget icon;
  final List<TextSpan> words;

  /// Whether the words are cut off where the line runs out.
  final bool flexible;
  final DateTime? since;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final text = Text.rich(
      TextSpan(
        children: [
          for (final (index, word) in words.indexed) ...[
            if (index > 0) const TextSpan(text: ' · '),
            word,
          ],
        ],
      ),
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: theme.textTheme.bodySmall?.copyWith(
        color: theme.colorScheme.onSurfaceVariant,
        fontFeatures: const [FontFeature.tabularFigures()],
      ),
    );
    return Tooltip(
      message: label,
      excludeFromSemantics: true,
      child: MergeSemantics(
        child: Semantics(
          button: true,
          selected: selected,
          expanded: selected,
          label: label,
          child: InkWell(
            onTap: onTap,
            borderRadius: BorderRadius.circular(6),
            child: ExcludeSemantics(
              child: Container(
                constraints: const BoxConstraints(minHeight: 40, minWidth: 40),
                padding: const EdgeInsets.symmetric(horizontal: 6),
                decoration: BoxDecoration(
                  color: selected
                      ? theme.colorScheme.onSurface.withValues(alpha: 0.12)
                      : null,
                  borderRadius: BorderRadius.circular(6),
                ),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  mainAxisAlignment: MainAxisAlignment.center,
                  spacing: 4,
                  children: [
                    icon,
                    if (words.isNotEmpty)
                      if (flexible) Flexible(child: text) else text,
                    if (since case final since?)
                      ManagementElapsed(since: since),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
