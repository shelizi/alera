import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera_mobile/src/design_system/layout/alera_dialog.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_branch_removal.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:flutter/material.dart';

/// Destructive confirmation for removing a managed workspace. [cascadeCount]
/// is the subtree size from `workspaceCascade.preview` (1 = no descendants).
/// Returns whether the local branch goes too, or null when the user cancels.
Future<bool?> showDeleteWorkspaceDialog(
  BuildContext context, {
  required WorkspaceSummary workspace,
  required int cascadeCount,
  bool offersBranchRemoval = false,
}) {
  return showDialog<bool>(
    context: context,
    builder: (context) => _DeleteWorkspaceDialog(
      workspace: workspace,
      cascadeCount: cascadeCount,
      offersBranchRemoval: offersBranchRemoval,
    ),
  );
}

/// The second question, for a branch with commits that are nowhere else.
Future<bool> confirmUnmergedBranchRemoval(
  BuildContext context,
  WorkspaceBranchNotMergedException unmerged,
) async {
  final values = <String, Object?>{
    'branch': unmerged.branch,
    'count': unmerged.commits,
  };
  final confirmed = await showDialog<bool>(
    context: context,
    builder: (context) => AleraConfirmDialog(
      title: mobileText(context, 'Delete Unmerged Branch?'),
      message: <String>[
        mobileText(
          context,
          unmerged.commits == null
              ? 'Alera cannot tell whether branch "{branch}" is merged. Commits that exist only there are lost when it is deleted.'
              : 'Commits of branch "{branch}" that are neither in the default branch nor pushed: {count}. They are lost when it is deleted.',
          values,
        ),
        mobileText(
          context,
          'Nothing has been closed or deleted yet. Cancel keeps everything as it is.',
        ),
      ].join('\n\n'),
      confirmLabel: mobileText(context, 'Remove with Branch'),
      cancelLabel: mobileText(context, 'Cancel'),
      destructive: true,
    ),
  );
  return confirmed == true;
}

class const _DeleteWorkspaceDialog({
  required final WorkspaceSummary workspace,
  required final int cascadeCount,
  required final bool offersBranchRemoval,
}) extends StatefulWidget {
  @override
  State<_DeleteWorkspaceDialog> createState() => _DeleteWorkspaceDialogState();
}

class _DeleteWorkspaceDialogState extends State<_DeleteWorkspaceDialog> {
  var _deleteBranch = false;

  @override
  Widget build(BuildContext context) {
    final workspace = widget.workspace;
    final branch = workspace.branch;
    final hasBranch = branch != null && branch.isNotEmpty;
    final theme = Theme.of(context);
    final descendants = widget.cascadeCount - 1;
    return AleraDialog(
      maxWidth: 420,
      child: Padding(
        padding: const EdgeInsets.all(AleraTokens.space20),
        child: SingleChildScrollView(
          child: Column(
            mainAxisSize: .min,
            crossAxisAlignment: .start,
            children: <Widget>[
              MobileText(
                'Delete Workspace',
                style: theme.textTheme.titleMedium,
              ),
              const SizedBox(height: AleraTokens.space12),
              Text(workspace.name, style: theme.textTheme.titleSmall),
              if (workspace.branch != null) ...<Widget>[
                const SizedBox(height: AleraTokens.spaceXs),
                Text(
                  workspace.branch!,
                  style: theme.textTheme.bodySmall?.copyWith(
                    fontFamily: AleraTokens.monoFontFamily,
                  ),
                ),
              ],
              if (descendants > 0) ...<Widget>[
                const SizedBox(height: AleraTokens.spaceMd),
                Text(
                  mobileText(
                    context,
                    descendants == 1
                        ? 'This workspace has {count} linked descendant. They will be unlinked, not deleted.'
                        : 'This workspace has {count} linked descendants. They will be unlinked, not deleted.',
                    {'count': descendants},
                  ),

                  style: theme.textTheme.bodySmall?.copyWith(
                    color: AleraTokens.warning,
                  ),
                ),
              ],
              const SizedBox(height: AleraTokens.spaceMd),
              MobileText(
                _deleteBranch
                    ? 'The worktree folder is deleted, including files ignored by Git. A worktree with uncommitted or untracked files is not deleted.'
                    : 'The worktree folder is deleted, including files ignored by Git. The branch and its commits are kept. A worktree with uncommitted or untracked files is not deleted.',
                style: theme.textTheme.bodyMedium?.copyWith(
                  color: AleraTokens.foregroundMuted,
                ),
              ),
              if (widget.offersBranchRemoval && hasBranch) ...<Widget>[
                const SizedBox(height: AleraTokens.spaceMd),
                CheckboxListTile(
                  contentPadding: EdgeInsets.zero,
                  controlAffinity: .leading,
                  value: _deleteBranch,
                  onChanged: (value) => setState(() => _deleteBranch = value!),
                  title: const MobileText('Also Delete Local Branch'),
                  subtitle: _deleteBranch
                      ? Text(
                          <String>[
                            mobileText(
                              context,
                              'The local branch "{branch}" is deleted too. Branches on a remote stay.',
                              {'branch': branch},
                            ),
                            if (workspace.reusesExistingBranch)
                              mobileText(
                                context,
                                'This branch was not created together with the worktree.',
                              ),
                          ].join(' '),
                        )
                      : null,
                ),
              ],
              const SizedBox(height: AleraTokens.space20),
              Row(
                children: <Widget>[
                  Expanded(
                    child: TextButton(
                      onPressed: () => Navigator.of(context).pop(),
                      child: const MobileText('Cancel'),
                    ),
                  ),
                  const SizedBox(width: AleraTokens.space8),
                  Expanded(
                    child: FilledButton(
                      style: FilledButton.styleFrom(
                        backgroundColor: AleraTokens.error,
                        foregroundColor: AleraTokens.onError,
                      ),
                      onPressed: () => Navigator.of(context).pop(_deleteBranch),
                      child: const MobileText('Delete'),
                    ),
                  ),
                ],
              ),
            ],
          ),
        ),
      ),
    );
  }
}
