import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/features/management_agent/application/management_path_text.dart';
import 'package:alera/src/features/workbench/presentation/terminal_path_drop.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';

/// Lets a worktree or file be dropped on the chat composer. Only its path is
/// written into the draft: nothing is sent, and the Agent gains no access.
Widget managementComposerDropTarget(
  BuildContext context,
  ManagementComposerEditor editor,
  Widget composer,
) => DragTarget<TerminalPathDragPayload>(
  onWillAcceptWithDetails: (_) => editor.editable,
  onAcceptWithDetails: (details) =>
      editor.edit((draft) => insertManagementPaths(draft, details.data.paths)),
  builder: (context, candidates, _) => Stack(
    children: [
      composer,
      if (candidates.isNotEmpty)
        Positioned.fill(
          child: IgnorePointer(
            child: DecoratedBox(
              key: const Key('management-composer-drop-hint'),
              decoration: BoxDecoration(
                color: AleraTokens.surfaceElevated,
                border: Border.all(color: AleraTokens.accent),
                borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
              ),
              child: Center(
                child: Text(
                  context.tr('Drop to insert the path'),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: Theme.of(context).textTheme.bodySmall,
                ),
              ),
            ),
          ),
        ),
    ],
  ),
);
