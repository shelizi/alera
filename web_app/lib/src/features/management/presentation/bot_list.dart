import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_management_ui/management_bots.dart';
import 'package:alera_mobile/management_client.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The Bots of a Host with their chats.
class const BotList({
  super.key,
  required final ManagementBotsController controller,
  required final bool connected,
  required final bool canControl,
  required final Future<void> Function() onCreate,
  required final void Function(ManagementBot bot, String? chat) onOpen,
  required final ValueChanged<ManagementBot> onMenu,
  required final void Function(ManagementBot bot, String chat) onChatMenu,

  /// Told where the list is clicked, which is where a menu opens.
  required final ValueChanged<Offset> onPointer,
}) extends StatefulWidget {
  @override
  State<BotList> createState() => _BotListState();
}

class _BotListState extends State<BotList> {
  bool _showArchived = false;

  @override
  Widget build(BuildContext context) {
    final BotList(:controller, :connected, :canControl) = widget;
    final bots = listManagementBots(
      controller.bots,
      controller.chats,
      sort: .smart,
      showArchived: _showArchived,
    );
    final error = controller.error;
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Container(
          height: AleraWebTokens.headerHeight,
          padding: const EdgeInsets.only(
            left: AleraTokens.space16,
            right: AleraTokens.space6,
          ),
          child: Row(
            children: [
              Expanded(
                child: ManagementText(
                  'Bots',
                  style: Theme.of(context).textTheme.titleSmall,
                ),
              ),
              IconAction(
                tooltip: managementText(
                  context,
                  _showArchived ? 'Show Active Only' : 'Show Archived',
                ),
                icon: LucideIcons.archive,
                selected: _showArchived,
                onPressed: () => setState(() => _showArchived = !_showArchived),
              ),
              IconAction(
                tooltip: managementText(context, 'New Bot'),
                icon: LucideIcons.plus,
                onPressed: canControl && controller.canAdd
                    ? () => unawaited(widget.onCreate())
                    : null,
              ),
            ],
          ),
        ),
        const Divider(height: 1, color: AleraTokens.borderSubtle),
        if (error != null)
          MaterialBanner(
            content: ManagementText(error),
            actions: [
              TextButton(
                onPressed: controller.clearError,
                child: const ManagementText('Close'),
              ),
            ],
          ),
        if (connected && !canControl)
          const Padding(
            padding: EdgeInsets.all(AleraTokens.space12),
            child: Text(
              'This browser can only read. Allow control in the desktop '
              'Management Agent settings to make changes.',
            ),
          ),
        Expanded(
          child: !controller.loaded
              ? error == null
                    ? const Center(child: CircularProgressIndicator())
                    : const SizedBox.shrink()
              : bots.isEmpty
              ? AleraEmptyState(
                  icon: LucideIcons.bot,
                  message: managementText(context, 'No Bots yet.'),
                )
              : Listener(
                  onPointerDown: (event) => widget.onPointer(event.position),
                  child: ListView(
                    children: [
                      for (final bot in bots)
                        MobileBotTile(
                          bot: bot,
                          chats: controller.chats,
                          busy: controller.busyBotId == bot.id,
                          onOpen: (chat) => widget.onOpen(bot, chat),
                          onMenu: canControl ? () => widget.onMenu(bot) : null,
                          onChatMenu: canControl && !bot.archived
                              ? (chat) => widget.onChatMenu(bot, chat)
                              : null,
                        ),
                    ],
                  ),
                ),
        ),
      ],
    );
  }
}
