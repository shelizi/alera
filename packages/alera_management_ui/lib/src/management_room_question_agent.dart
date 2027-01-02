import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_colors.dart';
import 'management_localizations.dart';
import 'management_transcript_line.dart';

/// Which Agent a card is about, the words a press types there, shown in full,
/// what became of them, and the way to its Terminal.
class ManagementQuestionAgentBlock extends StatelessWidget {
  const ManagementQuestionAgentBlock(
    this.agent, {
    super.key,
    this.onOpenTerminal,
    this.touch = false,
  });
  final ManagementQuestionAgent agent;
  final VoidCallback? onOpenTerminal;
  final bool touch;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    return Padding(
      padding: const EdgeInsets.only(top: 8),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          ManagementText(
            'Agent: {value}',
            values: {'value': agent.title},
            style: muted,
          ),
          ManagementText(
            'Project: {value}',
            values: {'value': agent.projectName},
            style: muted,
          ),
          ManagementText(
            'Worktree: {value}',
            values: {'value': agent.workspaceName},
            style: muted,
          ),
          if (agent.send case final words?) ...[
            const SizedBox(height: 8),
            ManagementText('Words to Send', style: muted),
            // Never folded: what is sent has to be seen completely.
            Text(
              words,
              key: const Key('management-room-send-words'),
              style: managementBody(context),
            ),
          ],
          if (agent.sent case final sent?) ...[
            const SizedBox(height: 8),
            _sent(context, sent),
          ],
          if (onOpenTerminal != null)
            Align(
              alignment: AlignmentDirectional.centerStart,
              child: SelectionContainer.disabled(
                child: TextButton.icon(
                  key: const Key('management-room-open-terminal'),
                  style: TextButton.styleFrom(
                    minimumSize: Size(0, touch ? 44 : 32),
                    padding: const EdgeInsets.symmetric(horizontal: 8),
                    tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                    foregroundColor: ManagementColors.link,
                  ),
                  onPressed: onOpenTerminal,
                  icon: const Icon(Icons.terminal, size: 16),
                  label: const ManagementText('Open Terminal'),
                ),
              ),
            ),
        ],
      ),
    );
  }

  /// Only says that the words left, never that they had any effect.
  Widget _sent(BuildContext context, ManagementSentWords sent) {
    final (sentence, color) = switch (sent.state) {
      ManagementSentState.sending => ('Sending…', ManagementColors.working),
      ManagementSentState.sent => ('Sent', null),
      ManagementSentState.pasted => (
        'Pasted, not sent yet.',
        ManagementColors.waiting,
      ),
      ManagementSentState.failed => (
        'The words were not sent.',
        ManagementColors.waiting,
      ),
      ManagementSentState.unknown => (
        'It is not known whether the words arrived. Open the Terminal to look.',
        ManagementColors.waiting,
      ),
    };
    final style = managementBody(context).copyWith(color: color);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ManagementText(sentence, style: style),
        // The reason is the sentence of the Host.
        if (sent.problem case final problem?)
          ManagementText(problem, style: style),
      ],
    );
  }
}
