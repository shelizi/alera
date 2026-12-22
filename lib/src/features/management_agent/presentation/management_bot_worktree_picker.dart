import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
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
                  onTap: () =>
                      Navigator.pop<ManagementBotWorktreeSelection>(context, (
                        target: ManagementBotWorktree.fromWorkspace(
                          choice.workspace,
                        ),
                      )),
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

class ManagementBotWorktreeActions extends StatelessWidget {
  const ManagementBotWorktreeActions({
    super.key,
    required this.sessionId,
    required this.target,
    required this.choice,
    required this.onChoose,
    required this.onOpen,
  });

  final String sessionId;
  final ManagementBotWorktree? target;
  final ManagementBotWorktreeChoice? choice;
  final VoidCallback? onChoose;
  final VoidCallback? onOpen;

  @override
  Widget build(BuildContext context) {
    final resolved = choice;
    return Padding(
      padding: const EdgeInsets.only(bottom: AleraTokens.space8),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (resolved != null)
            Tooltip(
              message: resolved.workspace.path,
              child: Text(
                '${resolved.project.name} / ${resolved.workspace.name}',
                style: Theme.of(context).textTheme.bodySmall,
                overflow: TextOverflow.ellipsis,
              ),
            )
          else if (target != null)
            Text(context.tr('Saved worktree is unavailable. Choose another.')),
          Wrap(
            spacing: AleraTokens.space4,
            children: [
              TextButton(
                key: ValueKey('management-bot-choose-worktree-$sessionId'),
                onPressed: onChoose,
                child: Text(context.tr('Choose Worktree')),
              ),
              if (target != null)
                TextButton(
                  key: ValueKey('management-bot-open-worktree-$sessionId'),
                  onPressed: onOpen,
                  child: Text(context.tr('Go to Worktree')),
                ),
            ],
          ),
        ],
      ),
    );
  }
}
