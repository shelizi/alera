import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_bot_labels.dart';
import 'management_colors.dart';
import 'management_folded_text.dart';
import 'management_localizations.dart';
import 'management_transcript_line.dart';

/// A conversation that was handed over to the lead. What the user wrote and
/// what its Agent says about it are kept apart.
class ManagementHandoffCard extends StatelessWidget {
  const ManagementHandoffCard({
    super.key,
    required this.handoff,
    this.onOpen,
    this.touch = false,
  });
  final ManagementRoomHandoff handoff;

  /// Shows the conversation. Null where it is out of reach.
  final ValueChanged<String>? onOpen;
  final bool touch;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: colors.onSurfaceVariant,
    );
    final open = onOpen;
    final about = [
      if (handoff.provider case final provider?)
        managementBotProviderName(provider),
      ?handoff.projectName,
      ?handoff.workspaceName,
    ];
    final title = Text(
      handoff.title,
      maxLines: 2,
      overflow: TextOverflow.ellipsis,
      style: managementBody(context).copyWith(
        fontWeight: FontWeight.w600,
        color: open == null ? null : ManagementColors.link,
      ),
    );
    return Container(
      margin: const EdgeInsets.only(left: 20, top: 4),
      padding: const EdgeInsets.all(12),
      constraints: const BoxConstraints(maxWidth: 560),
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(10),
        border: Border.all(color: colors.outlineVariant),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: 4,
        children: [
          ManagementText('Conversation Handed Over to the Lead', style: muted),
          if (open == null)
            title
          else
            Tooltip(
              message: managementText(context, 'Open Chat'),
              child: InkWell(
                key: ValueKey('management-handoff-${handoff.chatId}'),
                onTap: () => open(handoff.chatId),
                borderRadius: BorderRadius.circular(4),
                child: ConstrainedBox(
                  constraints: BoxConstraints(minHeight: touch ? 40 : 0),
                  child: Align(
                    alignment: AlignmentDirectional.centerStart,
                    heightFactor: 1,
                    child: title,
                  ),
                ),
              ),
            ),
          if (about.isNotEmpty) Text(about.join(' · '), style: muted),
          if (handoff.userWords.isNotEmpty) ...[
            const SizedBox(height: 4),
            ManagementText('What You Wrote There', style: muted),
            for (final words in handoff.userWords)
              Container(
                padding: const EdgeInsets.only(left: 8),
                decoration: const BoxDecoration(
                  border: Border(
                    left: BorderSide(width: 2, color: ManagementColors.mine),
                  ),
                ),
                child: ManagementFoldedText(
                  words,
                  style: managementBody(context),
                  touch: touch,
                ),
              ),
          ],
          const SizedBox(height: 4),
          ManagementText('Summary by the Agent, Not Verified', style: muted),
          ManagementFoldedText(
            handoff.summary,
            style: managementBody(context),
            touch: touch,
          ),
        ],
      ),
    );
  }
}
