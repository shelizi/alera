export 'workspace_git_history_commit_menus.dart';
export 'workspace_git_history_input_dialogs.dart';

import 'workspace_git_history_commit_menus.dart';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera/src/design_system/menus/alera_dropdown_entry.dart';
import 'package:alera/src/design_system/menus/alera_dropdown_submenu_entry.dart';
import 'package:alera/src/shared/infra/git/git_commit_ops_models.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:flutter/material.dart';

import 'workspace_git_history_ref_menus.dart';

export 'workspace_git_history_ref_actions.dart';
export 'workspace_git_history_ref_menus.dart';

/// Shows the actions available for a history reference at a global pointer
/// position. Unsupported reference kinds do not open an empty menu.
Future<GitHistoryRefMenuAction?> showGitHistoryRefMenu(
  BuildContext context,
  GitHistoryItemRef itemRef,
  Offset globalPosition, {
  required bool isCurrentBranch,
  bool canPullIntoCurrentBranch = false,
  bool canCompareBranches = false,
  bool canCompareWithCurrentBranch = false,
  bool hasExistingWorktree = false,
}) async {
  final kind = _gitHistoryRefMenuKind(itemRef);
  return showGitHistoryRefMenuForKind(
    context,
    itemRef,
    globalPosition,
    kind: switch (kind) {
      _GitHistoryRefMenuKind.localBranch => .localBranch,
      _GitHistoryRefMenuKind.remoteBranch => .remoteBranch,
      _GitHistoryRefMenuKind.tag => .tag,
      _GitHistoryRefMenuKind.unsupported => .unsupported,
    },
    isCurrentBranch: isCurrentBranch,
    canPullIntoCurrentBranch: canPullIntoCurrentBranch,
    canCompareBranches: canCompareBranches,
    canCompareWithCurrentBranch: canCompareWithCurrentBranch,
    hasExistingWorktree: hasExistingWorktree,
  );
}

/// Shows the actions available for a non-boundary history item.
Future<GitHistoryCommitMenuAction?> showGitHistoryCommitMenu(
  BuildContext context,
  GitHistoryItem item,
  Offset globalPosition, {
  String? currentBranchName,
  bool readOnly = false,
}) async {
  final position = _gitHistoryMenuPosition(context, globalPosition);
  if (position == null) {
    return null;
  }
  return showMenu<GitHistoryCommitMenuAction>(
    context: context,
    position: position,
    items: <PopupMenuEntry<GitHistoryCommitMenuAction>>[
      PopupMenuItem<GitHistoryCommitMenuAction>(
        key: const ValueKey<String>('git-history-commit-menu-identity'),
        enabled: false,
        height: 32,
        child: Text(
          '${context.tr('Commit')} · ${gitHistoryItemShortId(item)}',
          maxLines: 1,
          overflow: .ellipsis,
          style: Theme.of(context).textTheme.labelMedium?.copyWith(
            color: Theme.of(context).colorScheme.onSurface,
            fontWeight: .w700,
          ),
        ),
      ),
      const PopupMenuDivider(height: 1),
      const AleraDropdownEntry<GitHistoryCommitMenuAction>(
        value: .copyHash,
        label: 'Copy Commit Hash',
        localizeLabel: true,
        leading: Icon(AleraIcons.gitBranch, size: 16),
      ),
      const AleraDropdownEntry<GitHistoryCommitMenuAction>(
        value: .copySubject,
        label: 'Copy Commit Subject',
        localizeLabel: true,
        leading: Icon(AleraIcons.copy, size: 16),
      ),
      if (!readOnly) ...<PopupMenuEntry<GitHistoryCommitMenuAction>>[
        const PopupMenuDivider(),
        const AleraDropdownEntry<GitHistoryCommitMenuAction>(
          value: .addTag,
          label: 'Add Tag…',
          localizeLabel: true,
          leading: Icon(AleraIcons.tag, size: 16),
        ),
        const AleraDropdownEntry<GitHistoryCommitMenuAction>(
          value: .createBranch,
          label: 'Create Branch Here…',
          localizeLabel: true,
          leading: Icon(AleraIcons.gitBranch, size: 16),
        ),
        const AleraDropdownEntry<GitHistoryCommitMenuAction>(
          value: .openInWorktree,
          label: 'Create Worktree Here…',
          localizeLabel: true,
          leading: Icon(AleraIcons.folderSpecial, size: 16),
        ),
        const AleraDropdownEntry<GitHistoryCommitMenuAction>(
          value: .checkoutCommit,
          label: 'Checkout Commit',
          localizeLabel: true,
          leading: Icon(AleraIcons.forward, size: 16),
        ),
        const AleraDropdownEntry<GitHistoryCommitMenuAction>(
          value: .cherryPick,
          label: 'Cherry Pick',
          localizeLabel: true,
          leading: Icon(AleraIcons.gitCommit, size: 16),
        ),
        const AleraDropdownEntry<GitHistoryCommitMenuAction>(
          value: .revertCommit,
          label: 'Revert Commit',
          localizeLabel: true,
          leading: Icon(AleraIcons.restore, size: 16),
        ),
        AleraDropdownEntry<GitHistoryCommitMenuAction>(
          value: .dropCommit,
          label: 'Drop Commit',
          localizeLabel: true,
          enabled: item.parentIds.isNotEmpty,
          leading: const Icon(AleraIcons.delete, size: 16),
        ),
        AleraDropdownEntry<GitHistoryCommitMenuAction>(
          value: .mergeIntoCurrentBranch,
          label: 'Merge Into Current Branch',
          localizeLabel: true,
          enabled: currentBranchName?.trim().isNotEmpty ?? false,
          leading: const Icon(AleraIcons.gitMerge, size: 16),
        ),
        AleraDropdownEntry<GitHistoryCommitMenuAction>(
          value: .rebaseCurrentBranch,
          label: 'Rebase Current Branch Onto This Commit',
          localizeLabel: true,
          enabled: currentBranchName?.trim().isNotEmpty ?? false,
          leading: const Icon(AleraIcons.gitFork, size: 16),
        ),
        const PopupMenuDivider(),
        const AleraDropdownSubmenuEntry<
          GitHistoryCommitMenuAction,
          GitHistoryCommitMenuAction
        >(
          primaryValue: .resetMixed,
          label: 'Reset Current Branch Here',
          localizeLabel: true,
          leading: Icon(AleraIcons.restart, size: 16),
          childResult: _resetModeResult,
          children: <PopupMenuEntry<GitHistoryCommitMenuAction>>[
            AleraDropdownEntry<GitHistoryCommitMenuAction>(
              value: .resetSoft,
              label: 'Soft',
              localizeLabel: true,
            ),
            AleraDropdownEntry<GitHistoryCommitMenuAction>(
              value: .resetMixed,
              label: 'Mixed',
              localizeLabel: true,
              selected: true,
            ),
            AleraDropdownEntry<GitHistoryCommitMenuAction>(
              value: .resetHard,
              label: 'Hard',
              localizeLabel: true,
            ),
          ],
        ),
        const AleraDropdownEntry<GitHistoryCommitMenuAction>(
          value: .createArchive,
          label: 'Create Archive…',
          localizeLabel: true,
          leading: Icon(AleraIcons.archive, size: 16),
        ),
      ],
    ],
  );
}

GitHistoryCommitMenuAction _resetModeResult(GitHistoryCommitMenuAction value) =>
    value;

/// Asks the user to confirm detaching HEAD at [item]. The copy calls out the
/// detached state because commits made there do not move any branch.
Future<bool> showGitCheckoutCommitConfirmation(
  BuildContext context,
  GitHistoryItem item,
) async {
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (_) => AleraConfirmDialog(
      title: 'Checkout Commit?',
      message: context.trTemplate(
        'Detaches HEAD at {commit} "{subject}". '
        'Commits made in this state do not belong to a branch.',
        {'commit': gitHistoryItemShortId(item), 'subject': item.subject},
      ),
      confirmLabel: 'Checkout',
    ),
  );
  return confirmed ?? false;
}

/// Asks the user to confirm reverting [item] on the current branch.
Future<bool> showGitRevertCommitConfirmation(
  BuildContext context,
  GitHistoryItem item,
) async {
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (_) => AleraConfirmDialog(
      title: 'Revert Commit?',
      message: context.trTemplate(
        'Creates a new commit that reverts the changes in '
        '{commit} "{subject}".',
        {'commit': gitHistoryItemShortId(item), 'subject': item.subject},
      ),
      confirmLabel: 'Revert',
    ),
  );
  return confirmed ?? false;
}

/// Asks the user to confirm moving the current branch to [item]. A hard reset
/// is marked destructive because it discards working tree changes.
Future<bool> showGitResetToCommitConfirmation(
  BuildContext context,
  GitHistoryItem item,
  GitResetMode mode,
) async {
  final shortId = gitHistoryItemShortId(item);
  final subject = item.subject;
  final message = switch (mode) {
    GitResetMode.soft => context.trTemplate(
      'Moves the current branch to {commit} "{subject}". '
      'Staged and working tree changes are kept.',
      {'commit': shortId, 'subject': subject},
    ),
    GitResetMode.mixed => context.trTemplate(
      'Moves the current branch to {commit} "{subject}". '
      'Working tree changes are kept but become unstaged.',
      {'commit': shortId, 'subject': subject},
    ),
    GitResetMode.hard => context.trTemplate(
      'Moves the current branch to {commit} "{subject}" and discards all '
      'working tree changes. This cannot be undone.',
      {'commit': shortId, 'subject': subject},
    ),
  };
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (_) => AleraConfirmDialog(
      title: 'Reset Current Branch?',
      message: message,
      confirmLabel: 'Reset',
      destructive: mode == GitResetMode.hard,
    ),
  );
  return confirmed ?? false;
}

RelativeRect? _gitHistoryMenuPosition(
  BuildContext context,
  Offset globalPosition,
) {
  final overlay = Navigator.of(context).overlay?.context.findRenderObject();
  if (overlay is! RenderBox) {
    return null;
  }
  final position = overlay.globalToLocal(globalPosition);
  return RelativeRect.fromLTRB(
    position.dx,
    position.dy,
    overlay.size.width - position.dx,
    overlay.size.height - position.dy,
  );
}

enum _GitHistoryRefMenuKind { localBranch, remoteBranch, tag, unsupported }

_GitHistoryRefMenuKind _gitHistoryRefMenuKind(GitHistoryItemRef itemRef) {
  final category = itemRef.category;
  if (category == GitHistoryRefCategory.branches ||
      (category == null && itemRef.id.startsWith('refs/heads/'))) {
    return _GitHistoryRefMenuKind.localBranch;
  }
  if (category == GitHistoryRefCategory.remoteBranches ||
      (category == null && itemRef.id.startsWith('refs/remotes/'))) {
    return _GitHistoryRefMenuKind.remoteBranch;
  }
  if (category == GitHistoryRefCategory.tags ||
      (category == null && itemRef.id.startsWith('refs/tags/'))) {
    return _GitHistoryRefMenuKind.tag;
  }
  return _GitHistoryRefMenuKind.unsupported;
}
