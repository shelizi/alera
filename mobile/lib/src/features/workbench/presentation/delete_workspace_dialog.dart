import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/layout/alera_dialog.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:flutter/material.dart';

class const DeleteWorkspaceDecision({required final bool deleteBranch});

/// Destructive confirmation for removing a managed workspace. [cascadeCount]
/// is the subtree size from `workspaceCascade.preview` (1 = no descendants).
Future<DeleteWorkspaceDecision?> showDeleteWorkspaceDialog(
  BuildContext context, {
  required WorkspaceSummary workspace,
  required int cascadeCount,
}) {
  return showDialog<DeleteWorkspaceDecision>(
    context: context,
    builder: (context) => _DeleteWorkspaceDialog(
      workspace: workspace,
      cascadeCount: cascadeCount,
    ),
  );
}

class const _DeleteWorkspaceDialog({
  required final WorkspaceSummary workspace,
  required final int cascadeCount,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final descendants = cascadeCount - 1;
    final deleteBranch = !workspace.reusesExistingBranch;
    return AleraDialog(
      maxWidth: 420,
      child: Padding(
        padding: const EdgeInsets.all(AleraTokens.space20),
        child: Column(
          mainAxisSize: .min,
          crossAxisAlignment: .start,
          children: <Widget>[
            MobileText('Delete Workspace', style: theme.textTheme.titleMedium),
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
              deleteBranch
                  ? 'The Alera-created branch will also be deleted.'
                  : 'The existing branch will be preserved.',
              style: theme.textTheme.bodyMedium?.copyWith(
                color: AleraTokens.foregroundMuted,
              ),
            ),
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
                    onPressed: () => Navigator.of(
                      context,
                    ).pop(DeleteWorkspaceDecision(deleteBranch: deleteBranch)),
                    child: const MobileText('Delete'),
                  ),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
