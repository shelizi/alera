import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/layout/alera_dialog.dart';
import 'package:alera/src/design_system/layout/alera_dialog_header.dart';
import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera_management_ui/management_bots.dart';
import 'package:flutter/material.dart';

/// Returns the chat to open, if the user asked for one.
Future<String?> showManagementBotSchedules(
  BuildContext context,
  ManagementBotsController controller,
  ManagementBot bot,
) => showDialog<String>(
  context: context,
  builder: (context) => AleraDialog(
    maxWidth: AleraTokens.dialogWideWidth,
    child: Padding(
      padding: const EdgeInsets.all(AleraTokens.space20),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: AleraTokens.space12,
        children: [
          AleraDialogHeader(
            title: '${context.tr('Schedules')} · ${bot.name}',
            onClose: () => Navigator.pop(context),
          ),
          Flexible(
            child: ManagementBotSchedulesView(
              controller: controller,
              botId: bot.id,
              onOpenChat: (chat) => Navigator.pop(context, chat),
            ),
          ),
        ],
      ),
    ),
  ),
);

/// Returns the Agent that continues the chat.
Future<String?> showManagementAgentChoice(
  BuildContext context, {
  required String? current,
  required Future<List<String>> Function() load,
}) {
  final agents = load();
  return showDialog<String>(
    context: context,
    builder: (context) => AlertDialog(
      title: Text(context.tr('Change Agent')),
      content: ConstrainedBox(
        constraints: const BoxConstraints(
          maxWidth: AleraTokens.dialogCompactWidth,
        ),
        child: FutureBuilder<List<String>>(
          future: agents,
          builder: (context, found) {
            final choices = [
              for (final id in found.data ?? const <String>[])
                if (id != current) id,
            ];
            return Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Text(
                  context.tr(
                    'The new Agent reads the earlier conversation before it answers. Its model and mode start from their defaults.',
                  ),
                ),
                const SizedBox(height: AleraTokens.space12),
                if (found.connectionState != ConnectionState.done)
                  Text(context.tr('Checking available Agents…'))
                else if (choices.isEmpty)
                  Text(
                    context.tr(
                      'No Agent is ready to use. Install and sign in to one first.',
                    ),
                  ),
                for (final id in choices)
                  ListTile(
                    key: ValueKey('management-agent-choice-$id'),
                    title: Text(managementBotProviderName(id)),
                    onTap: () => Navigator.pop(context, id),
                  ),
              ],
            );
          },
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: Text(context.tr('Cancel')),
        ),
      ],
    ),
  );
}
