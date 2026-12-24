import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera/src/features/management_agent/application/management_bot_worktree.dart';
import 'package:flutter/material.dart';

typedef ManagementBotWorktreeSelection = ({ManagementBotWorktree? target});

class ManagementBotWorktreePicker extends StatelessWidget {
  const ManagementBotWorktreePicker({
    super.key,
    required this.choices,
    required this.saved,
  });

  final List<ManagementBotWorktreeChoice> choices;
  final ManagementBotWorktree? saved;

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: Text(context.tr('Choose a Project and Worktree')),
    content: SizedBox(
      width: AleraTokens.dialogWidth,
      height: AleraTokens.dialogMaxHeight / 2,
      child: choices.isEmpty
          ? Text(context.tr('No available worktrees.'))
          : ListView.builder(
              itemCount: choices.length,
              itemBuilder: (context, index) {
                final choice = choices[index];
                return ListTile(
                  key: ValueKey(
                    'management-bot-worktree-option-${choice.workspace.id}',
                  ),
                  title: Text(
                    '${choice.project.name} / ${choice.workspace.name}',
                  ),
                  subtitle: Text(choice.workspace.path),
                  selected: saved?.matches(choice.workspace) ?? false,
                  onTap: () => Navigator.pop<ManagementBotWorktreeSelection>(
                    context,
                    (target: managementBotWorktreeOf(choice.workspace)),
                  ),
                );
              },
            ),
    ),
    actions: [
      if (saved != null)
        TextButton(
          onPressed: () => Navigator.pop<ManagementBotWorktreeSelection>(
            context,
            (target: null),
          ),
          child: Text(context.tr('Clear Worktree')),
        ),
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: Text(context.tr('Cancel')),
      ),
    ],
  );
}
