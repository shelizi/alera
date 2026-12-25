import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/features/management_agent/presentation/management_bot_avatar.dart';
import 'package:flutter/material.dart';

/// Shown before the first Bot, so the section explains itself.
class ManagementBotsEmptyCard extends StatelessWidget {
  const ManagementBotsEmptyCard({
    super.key,
    required this.onNewBot,
    required this.onBrowseTemplates,
  });

  final VoidCallback? onNewBot;
  final VoidCallback? onBrowseTemplates;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Container(
      key: const Key('sidebar-bots-empty'),
      padding: const EdgeInsets.all(AleraTokens.space12),
      decoration: BoxDecoration(
        color: AleraTokens.surfaceElevated,
        borderRadius: BorderRadius.circular(AleraTokens.radiusLg),
        border: Border.all(color: AleraTokens.border),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              Expanded(
                child: Text(
                  context.tr('Your AI Teammate'),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: theme.textTheme.titleSmall,
                ),
              ),
              for (final id in const ['bot', 'rocket', 'pet']) ...[
                const SizedBox(width: AleraTokens.space2),
                ManagementBotAvatar(picture: id),
              ],
            ],
          ),
          const SizedBox(height: AleraTokens.space4),
          Text(
            context.tr('Give it a job. It remembers what matters.'),
            style: theme.textTheme.bodySmall?.copyWith(
              color: AleraTokens.foregroundMuted,
            ),
          ),
          const SizedBox(height: AleraTokens.space8),
          Wrap(
            spacing: AleraTokens.space4,
            children: [
              FilledButton.icon(
                key: const Key('sidebar-bots-empty-new'),
                style: FilledButton.styleFrom(
                  visualDensity: VisualDensity.compact,
                ),
                onPressed: onNewBot,
                icon: const Icon(AleraIcons.add, size: AleraTokens.iconMd),
                label: Text(context.tr('New Bot')),
              ),
              TextButton(
                style: TextButton.styleFrom(
                  visualDensity: VisualDensity.compact,
                ),
                onPressed: onBrowseTemplates,
                child: Text(context.tr('Browse Templates')),
              ),
            ],
          ),
        ],
      ),
    );
  }
}
