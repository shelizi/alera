import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_localizations.dart';

enum ManagementReviewView { changes, graph }

/// Shows a worktree beside the chat, without going to it.
typedef ManagementReviewOpener = void Function(
  ManagementReviewTarget target,
  ManagementReviewView view,
);

/// Below a card of the group chat that is about a worktree.
class ManagementReviewButtons extends StatelessWidget {
  const ManagementReviewButtons({
    super.key,
    required this.target,
    required this.onOpen,
    required this.touch,
  });
  final ManagementReviewTarget target;
  final ManagementReviewOpener onOpen;
  final bool touch;

  /// Only the icons, as high as the other buttons of a narrow card. A long
  /// press says what each does.
  List<Widget> icons(BuildContext context, double height) => [
    for (final (view, icon, label) in _views)
      IconButton.outlined(
        key: ValueKey('management-review-${view.name}'),
        tooltip: managementText(context, label),
        onPressed: () => onOpen(target, view),
        iconSize: 18,
        padding: EdgeInsets.zero,
        constraints: BoxConstraints.tight(Size.square(height)),
        style: IconButton.styleFrom(
          tapTargetSize: MaterialTapTargetSize.shrinkWrap,
          side: BorderSide(color: Theme.of(context).colorScheme.outline),
          shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
        ),
        icon: Icon(icon),
      ),
  ];

  static const _views = [
    (ManagementReviewView.changes, Icons.difference_outlined, 'View Changes'),
    (ManagementReviewView.graph, Icons.account_tree_outlined, 'Git Graph'),
  ];

  @override
  Widget build(BuildContext context) {
    final style = OutlinedButton.styleFrom(
      visualDensity: VisualDensity.compact,
      padding: const EdgeInsets.symmetric(horizontal: 8),
      minimumSize: Size(0, touch ? 36 : 26),
      tapTargetSize: MaterialTapTargetSize.shrinkWrap,
      textStyle: Theme.of(context).textTheme.labelMedium,
    );
    return Padding(
      padding: const EdgeInsets.only(left: 20, top: 6),
      child: Wrap(
        spacing: 6,
        runSpacing: 6,
        children: [
          for (final (view, icon, label) in _views)
            OutlinedButton.icon(
              key: ValueKey('management-review-${view.name}'),
              style: style,
              onPressed: () => onOpen(target, view),
              icon: Icon(icon, size: 14),
              label: ManagementText(label),
            ),
        ],
      ),
    );
  }
}
