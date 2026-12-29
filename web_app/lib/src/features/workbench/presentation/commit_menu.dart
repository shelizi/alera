import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/context_menu.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/features/workbench/application/workspace_merge.dart';
import 'package:alera_web/src/features/workbench/presentation/choice_dialog.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// What can be done with one commit.
class const CommitMenu({
  required final BuildContext context,
  required final WorkspaceMerge git,
  required final Future<void> Function(Future<String?> Function() change) run,
  final bool readOnly = false,
}) {
  void show(MobileWorkspaceGitCommit commit, Offset position) {
    final client = git.client;
    final commits = !readOnly && client.supportsWorkspaceGitCommitActions;
    MenuEntry entry(
      String label,
      IconData icon,
      Future<void> Function() action,
    ) => .new(label: label, icon: icon, onSelected: () => unawaited(action()));
    unawaited(
      showContextMenu(context, position, [
        if (commits) ...[
          entry(
            'Create Branch Here',
            LucideIcons.gitBranchPlus,
            () => _name(.createBranchAtCommit, commit, 'Create Branch Here'),
          ),
          entry(
            'Create Tag Here',
            LucideIcons.tag,
            () => _name(.createTag, commit, 'Create Tag Here'),
          ),
          MenuEntry.divider,
          entry(
            'Cherry-Pick',
            LucideIcons.cherry,
            () => _replay(
              .cherryPick,
              commit,
              'Cherry-Pick',
              'The changes of this commit are committed again on the current branch.',
            ),
          ),
          entry(
            'Revert Commit',
            LucideIcons.undo2,
            () => _replay(
              .revert,
              commit,
              'Revert Commit',
              'A new commit undoes the changes of this one.',
            ),
          ),
        ],
        if (!readOnly && client.supportsWorkspaceGitHistoryMutate)
          entry(
            'Reset Branch to Here',
            LucideIcons.history,
            () => _reset(commit),
          ),
        if (commits) MenuEntry.divider,
        entry(
          'Copy Commit ID',
          LucideIcons.copy,
          () => Clipboard.setData(.new(text: commit.id)),
        ),
        entry(
          'Copy Message',
          LucideIcons.copy,
          () => Clipboard.setData(
            .new(
              text: commit.message.trim().isEmpty
                  ? commit.summary
                  : commit.message.trim(),
            ),
          ),
        ),
      ]),
    );
  }

  Future<void> _name(
    MobileGitIntegrationAction action,
    MobileWorkspaceGitCommit commit,
    String title,
  ) async {
    final name = await askName(
      context,
      title: title,
      current: '',
      action: 'Create',
      invalid: (name) => validMobileLocalBranchName(name)
          ? null
          : 'This name cannot be used here.',
    );
    if (name == null || !context.mounted) return;
    await run(() async {
      await git.name(action, commit, name);
      return null;
    });
  }

  Future<void> _replay(
    MobileGitIntegrationAction action,
    MobileWorkspaceGitCommit commit,
    String title,
    String message,
  ) async {
    final confirmed = await confirmAction(
      context,
      title: title,
      message: '${context.tr(message)}\n\n${commit.summary}',
      action: title,
    );
    if (!confirmed || !context.mounted) return;
    await run(() => git.replay(action, commit));
  }

  Future<void> _reset(MobileWorkspaceGitCommit commit) async {
    final mode = await showDialog<Choice<MobileGitResetMode>>(
      context: context,
      builder: (_) => ChoiceDialog(
        title: context.tr('Reset Branch to Here'),
        message: commit.summary,
        choices: [
          for (final (mode, label, detail) in const [
            (
              MobileGitResetMode.soft,
              'Soft',
              'Keeps all changes and leaves them staged.',
            ),
            (
              MobileGitResetMode.mixed,
              'Mixed',
              'Keeps all changes in the files, but not staged.',
            ),
            (
              MobileGitResetMode.hard,
              'Hard',
              'Discards all changes since this commit. This cannot be undone.',
            ),
          ])
            .new(mode, context.tr(label), detail: context.tr(detail)),
        ],
      ),
    );
    if (mode == null || !context.mounted) return;
    if (mode.value == .hard) {
      final confirmed = await confirmAction(
        context,
        title: 'Discard Everything Since This Commit?',
        message: 'Later commits leave this branch, and uncommitted changes to tracked files are lost.',
        action: 'Reset Branch',
      );
      if (!confirmed || !context.mounted) return;
    }
    await run(() => git.replay(.reset, commit, resetMode: mode.value));
  }
}
