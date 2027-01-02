import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_localizations.dart';

enum ManagementReviewView { changes, graph }

/// Shows a worktree beside the chat, without going to it.
typedef ManagementReviewOpener = void Function(
  ManagementReviewTarget target,
  ManagementReviewView view,
);

/// The buttons of a card of the group chat that is about a worktree.
class ManagementReviewButtons {
  const ManagementReviewButtons({required this.target, required this.onOpen});
  final ManagementReviewTarget target;
  final ManagementReviewOpener onOpen;

  /// Without [labelled] only the icons show, and a long press says what each
  /// does.
  List<Widget> buttons(
    BuildContext context, {
    required double height,
    required bool labelled,
  }) {
    final theme = Theme.of(context);
    final side = BorderSide(color: theme.colorScheme.outline);
    final shape = RoundedRectangleBorder(
      borderRadius: BorderRadius.circular(8),
    );
    return [
      for (final (view, icon, label) in _views)
        if (labelled)
          OutlinedButton.icon(
            key: ValueKey('management-review-${view.name}'),
            style: OutlinedButton.styleFrom(
              padding: const EdgeInsets.symmetric(horizontal: 10),
              minimumSize: Size(0, height),
              tapTargetSize: MaterialTapTargetSize.shrinkWrap,
              visualDensity: VisualDensity.standard,
              textStyle: theme.textTheme.labelMedium,
              side: side,
              shape: shape,
            ),
            onPressed: () => onOpen(target, view),
            icon: Icon(icon, size: 14),
            label: ManagementText(label, maxLines: 1),
          )
        else
          IconButton.outlined(
            key: ValueKey('management-review-${view.name}'),
            tooltip: managementText(context, label),
            onPressed: () => onOpen(target, view),
            iconSize: 18,
            padding: EdgeInsets.zero,
            constraints: BoxConstraints.tight(Size.square(height)),
            style: IconButton.styleFrom(
              tapTargetSize: MaterialTapTargetSize.shrinkWrap,
              side: side,
              shape: shape,
            ),
            icon: Icon(icon),
          ),
    ];
  }

  static const _views = [
    (ManagementReviewView.changes, Icons.difference_outlined, 'View Changes'),
    (ManagementReviewView.graph, Icons.account_tree_outlined, 'Git Graph'),
  ];
}
