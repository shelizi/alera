import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/forms/alera_checkbox.dart';
import 'package:alera/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_branch_removal.dart';
import 'package:flutter/material.dart';

/// Asks before a worktree is removed. Returns whether its local branch goes
/// too, or null when the user cancels.
Future<bool?> showWorkspaceRemovalDialog(
  BuildContext context, {
  required Workspace workspace,
  required String title,
  required String message,
  required bool offersBranchRemoval,
}) async {
  var deleteBranch = false;
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (_) => _WorkspaceRemovalDialog(
      workspace: workspace,
      title: title,
      message: message,
      offersBranchRemoval: offersBranchRemoval,
      onDeleteBranch: (value) => deleteBranch = value,
    ),
  );
  return confirmed == true ? deleteBranch : null;
}

/// The second question, for a branch with commits that are nowhere else.
Future<bool> confirmUnmergedBranchRemoval(
  BuildContext context,
  WorkspaceBranchNotMergedException unmerged,
) async {
  final values = <String, String>{
    'branch': unmerged.branch,
    'count': '${unmerged.commits}',
  };
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (context) => AleraConfirmDialog(
      title: 'Delete Unmerged Branch?',
      message: <String>[
        context.trTemplate(
          unmerged.commits == null
              ? 'Alera cannot tell whether branch "{branch}" is merged. Commits that exist only there are lost when it is deleted.'
              : 'Commits of branch "{branch}" that are neither in the default branch nor pushed: {count}. They are lost when it is deleted.',
          values,
        ),
        context.tr(
          'Nothing has been closed or deleted yet. Cancel keeps everything as it is.',
        ),
      ].join('\n\n'),
      confirmLabel: 'Remove with Branch',
      destructive: true,
    ),
  );
  return confirmed == true;
}

class const _WorkspaceRemovalDialog({
  required final Workspace workspace,
  required final String title,
  required final String message,
  required final bool offersBranchRemoval,
  required final ValueChanged<bool> onDeleteBranch,
}) extends StatefulWidget {
  @override
  State<_WorkspaceRemovalDialog> createState() =>
      _WorkspaceRemovalDialogState();
}

class _WorkspaceRemovalDialogState extends State<_WorkspaceRemovalDialog> {
  var _deleteBranch = false;

  @override
  Widget build(BuildContext context) {
    final branch = widget.workspace.branch;
    final hasBranch = branch != null && branch.isNotEmpty;
    return AleraConfirmDialog(
      title: widget.title,
      message: widget.message,
      confirmLabel: _deleteBranch ? 'Remove with Branch' : 'Remove Worktree',
      destructive: true,
      option: hasBranch ? _branchChoice(context, branch) : null,
    );
  }

  Widget _branchChoice(BuildContext context, String branch) {
    final notes = <String>[
      context.trTemplate(
        _deleteBranch
            ? 'The local branch "{branch}" is deleted too. Branches on a remote stay.'
            : 'The branch "{branch}" and its commits are kept.',
        <String, String>{'branch': branch},
      ),
      if (_deleteBranch && widget.workspace.reusesExistingBranch)
        context.tr('This branch was not created together with the worktree.'),
    ];
    return Column(
      crossAxisAlignment: .start,
      children: <Widget>[
        if (widget.offersBranchRemoval)
          AleraCheckbox(
            value: _deleteBranch,
            label: 'Also Delete Local Branch',
            onChanged: (value) {
              setState(() => _deleteBranch = value);
              widget.onDeleteBranch(value);
            },
          ),
        Text(
          notes.join(' '),
          style: Theme.of(context).textTheme.bodySmall
              ?.copyWith(color: AleraTokens.foregroundMuted),
        ),
      ],
    );
  }
}
