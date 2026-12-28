import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:flutter/material.dart';

/// Asks before the folder of [workspace] is deleted. Answers whether its branch
/// goes as well, or null when nothing is to be removed.
Future<bool?> askWorkspaceRemoval(
  BuildContext context, {
  required WorkspaceSummary workspace,

  /// Whether the Host can delete the branch only when that loses no commits,
  /// or after a second question.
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

/// The second question, for a branch with commits that no other branch has.
Future<bool> confirmUnmergedBranch(BuildContext context, String branch) =>
    confirmAction(
      context,
      title: 'Delete a Branch That Is Not Merged?',
      message: context.tr(
        'The branch {branch} has commits that are not merged. Deleting it can lose them.',
        {'branch': branch},
      ),
      action: 'Delete Branch',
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
    final branch = workspace.branch;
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
                if (branch != null && !_deleteBranch)
                  context.tr('The branch {branch} is kept.', {
                    'branch': branch,
                  }),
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
