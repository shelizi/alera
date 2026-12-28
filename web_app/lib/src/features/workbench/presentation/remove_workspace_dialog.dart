import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:flutter/material.dart';

/// Asks before the folder of [workspace] is deleted. Answers whether its branch
/// goes as well, or null when nothing is to be removed.
Future<bool?> askWorkspaceRemoval(
  BuildContext context, {
  required WorkspaceSummary workspace,

  /// Whether the Host asks again before commits are lost.
  required bool canDeleteBranch,
  required bool hasChildren,
}) => showDialog<bool>(
  context: context,
  builder: (_) => _RemoveWorkspaceDialog(
    workspace: workspace,
    canDeleteBranch: canDeleteBranch,
    hasChildren: hasChildren,
  ),
);

/// The second question, for a branch with commits that are nowhere else.
Future<bool> confirmUnmergedBranch(
  BuildContext context,
  WorkspaceBranchNotMergedException unmerged,
) => confirmAction(
  context,
  title: 'Delete a Branch That Is Not Merged?',
  message: [
    context.tr(
      unmerged.commits == null
          ? 'It is not known whether the branch {branch} is merged. Commits that exist only there are lost when it is deleted.'
          : 'Commits of the branch {branch} that are neither in the default branch nor pushed: {count}. They are lost when it is deleted.',
      {'branch': unmerged.branch, 'count': unmerged.commits},
    ),
    context.tr('Nothing was closed or deleted yet.'),
  ].join('\n'),
  action: 'Remove with Branch',
);

class const _RemoveWorkspaceDialog({
  required final WorkspaceSummary workspace,
  required final bool canDeleteBranch,
  required final bool hasChildren,
}) extends StatefulWidget {
  @override
  State<_RemoveWorkspaceDialog> createState() => _RemoveWorkspaceDialogState();
}

class _RemoveWorkspaceDialogState extends State<_RemoveWorkspaceDialog> {
  bool _deleteBranch = false;

  @override
  Widget build(BuildContext context) {
    final workspace = widget.workspace;
    final branch = switch (workspace.branch) {
      '' => null,
      final branch => branch,
    };
    return AlertDialog(
      title: Text(
        context.tr('Remove {workspace}?', {'workspace': workspace.name}),
      ),
      content: SingleChildScrollView(
        child: Column(
          mainAxisSize: .min,
          crossAxisAlignment: .stretch,
          spacing: AleraTokens.space12,
          children: [
            SelectableText(
              [
                context.tr(
                  'Its folder and the files that Git ignores are permanently deleted from the Host.',
                ),
                if (branch != null)
                  context.tr(
                    _deleteBranch
                        ? 'The local branch {branch} is deleted too. Branches on a remote are kept.'
                        : 'The branch {branch} is kept.',
                    {'branch': branch},
                  ),
                if (_deleteBranch && workspace.reusesExistingBranch)
                  context.tr(
                    'This branch was not created together with the workspace.',
                  ),
                context.tr(
                  'It cannot be removed while it has uncommitted changes.',
                ),
                if (widget.hasChildren)
                  context.tr(
                    'Its child workspaces are kept, but no longer nested.',
                  ),
              ].join('\n'),
            ),
            if (branch != null && widget.canDeleteBranch)
              CheckboxListTile(
                value: _deleteBranch,
                onChanged: (value) =>
                    setState(() => _deleteBranch = value ?? false),
                contentPadding: EdgeInsets.zero,
                controlAffinity: .leading,
                title: const Tr('Also Delete the Local Branch'),
                subtitle: Text(branch),
              ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: const Tr('Cancel'),
        ),
        FilledButton(
          onPressed: () => Navigator.of(context).pop(_deleteBranch),
          child: const Tr('Remove'),
        ),
      ],
    );
  }
}
