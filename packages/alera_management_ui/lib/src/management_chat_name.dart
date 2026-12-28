import 'package:alera_management/alera_management.dart';
import 'package:flutter/widgets.dart';

import 'management_localizations.dart';

/// The title of a chat of a Bot, for places where the Bot itself is known.
/// Titles the Host gives by itself are shown in the language of the app.
String managementBotChatTitle(BuildContext context, String bot, String title) =>
    title.isEmpty || title == 'New session'
    ? managementText(context, 'New Chat')
    : title == '$bot in Group Chat'
    ? managementText(context, '{name} in Group Chat', {'name': bot})
    : title;

/// The Bot whose chat a row is. An older Host does not tell.
ManagementJson managementRowBot(ManagementJson row) =>
    row['bot'] is Map ? managementJson(row['bot']) : const {};

/// What a row of the Host is called in a list of all chats. Every chat of a
/// Bot tells whose it is, and the main chat goes by the name of the Bot.
String managementChatName(BuildContext context, ManagementJson row) {
  final record = managementJson(row['record']);
  final title = record['title']?.toString() ?? '';
  final bot = managementRowBot(row);
  final name = bot['name']?.toString() ?? '';
  if (name.isEmpty) {
    return title == 'New session' && record['revision'] == 0
        ? managementText(context, 'New session')
        : title;
  }
  if (bot['home'] == true) return name;
  final own = managementBotChatTitle(context, name, title);
  return title.startsWith(name) ? own : '$name · $own';
}
