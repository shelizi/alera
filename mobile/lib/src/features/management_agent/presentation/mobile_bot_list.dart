import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_management_ui/management_bots.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:flutter/material.dart';

String mobileBotChatLabel(
  BuildContext context,
  ManagementBot bot,
  ManagementBotChat? chat,
) {
  final title = chat?.title ?? '';
  if (chat?.id == bot.homeSessionId || title.isEmpty) return bot.name;
  return managementBotChatTitle(context, bot.name, title);
}

/// One Bot and, when it has more than its Home, all of its chats.
class MobileBotTile extends StatelessWidget {
  const MobileBotTile({
    super.key,
    required this.bot,
    required this.chats,
    required this.busy,
    required this.onOpen,
    required this.onMenu,
    required this.onChatMenu,
  });

  final ManagementBot bot;
  final Map<String, ManagementBotChat> chats;
  final bool busy;

  /// Null opens Home.
  final ValueChanged<String?> onOpen;
  final VoidCallback? onMenu;
  final ValueChanged<String>? onChatMenu;

  @override
  Widget build(BuildContext context) {
    final presence = managementBotPresence(bot, chats);
    final menu = onMenu;
    return Column(
      children: [
        ListTile(
          key: ValueKey('mobile-bot-${bot.id}'),
          minTileHeight: AleraTokens.minTapTarget,
          enabled: !bot.archived,
          leading: Icon(
            managementBotIcons[bot.avatar] ?? managementBotIcons['bot'],
          ),
          title: Row(
            spacing: AleraTokens.spaceSm,
            children: [
              Flexible(child: Text(bot.name, overflow: TextOverflow.ellipsis)),
              if (bot.pinned)
                const Icon(Icons.push_pin, size: AleraTokens.iconSm),
            ],
          ),
          subtitle: bot.archived
              ? const ManagementText('Archived')
              : presence != ManagementBotPresence.idle
              ? _Presence(presence)
              : bot.purpose.isEmpty
              ? null
              : Text(bot.purpose, maxLines: 1, overflow: TextOverflow.ellipsis),
          trailing: busy
              ? const SizedBox.square(
                  dimension: AleraTokens.space20,
                  child: CircularProgressIndicator(
                    strokeWidth: AleraTokens.strokeSm,
                  ),
                )
              : menu == null
              ? null
              : IconButton(
                  tooltip: managementText(context, 'Bot Actions'),
                  icon: const Icon(Icons.more_vert),
                  onPressed: menu,
                ),
          onTap: () => onOpen(null),
        ),
        if (!bot.archived && bot.sessionIds.length > 1)
          for (final id in bot.sessionIds) _chat(context, id),
      ],
    );
  }

  Widget _chat(BuildContext context, String id) {
    final chat = chats[id];
    final presence = chat?.presence ?? ManagementBotPresence.idle;
    final home = id == bot.homeSessionId;
    final menu = onChatMenu;
    return ListTile(
      key: ValueKey('mobile-bot-chat-$id'),
      minTileHeight: AleraTokens.minTapTarget,
      contentPadding: const EdgeInsetsDirectional.only(
        start: AleraTokens.space48,
        end: AleraTokens.spaceXl,
      ),
      leading: Icon(home ? Icons.home_outlined : Icons.chat_bubble_outline),
      title: Text(
        home
            ? bot.name
            : chat == null
            ? managementText(context, 'New Chat')
            : mobileBotChatLabel(context, bot, chat),
        overflow: TextOverflow.ellipsis,
      ),
      subtitle: presence == ManagementBotPresence.idle
          ? home
                ? const ManagementText('Home Chat')
                : null
          : _Presence(presence),
      trailing: menu == null
          ? null
          : IconButton(
              tooltip: managementText(context, 'Chat Actions'),
              icon: const Icon(Icons.more_vert),
              onPressed: () => menu(id),
            ),
      onTap: () => onOpen(id),
    );
  }
}

class _Presence extends StatelessWidget {
  const _Presence(this.presence);
  final ManagementBotPresence presence;
  @override
  Widget build(BuildContext context) {
    final waits = presence == ManagementBotPresence.needsYou;
    return ManagementText(
      waits ? 'Needs You' : 'Working',
      style: TextStyle(
        color: waits ? AleraTokens.warning : AleraTokens.success,
      ),
    );
  }
}
