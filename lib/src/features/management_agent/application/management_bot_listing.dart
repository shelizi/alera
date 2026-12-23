import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera/src/features/management_agent/application/management_bots_store.dart';

enum ManagementBotSort { smart, manual, name }

enum ManagementBotPresence { idle, working, needsYou }

/// One conversation as last reported by the Host.
final class ManagementBotChat {
  const ManagementBotChat({
    required this.id,
    required this.title,
    this.provider,
    this.revision = 0,
    this.archived = false,
    this.pinned = false,
    this.phase = 'stopped',
    this.pendingApprovals = 0,
    this.updatedAt = '',
  });

  /// Null when the row carries no usable identity.
  static ManagementBotChat? fromRow(ManagementJson row) {
    final record = row['record'] is Map
        ? managementJson(row['record'])
        : const <String, Object?>{};
    final live = row['live'] is Map
        ? managementJson(row['live'])
        : const <String, Object?>{};
    final id = record['id'];
    if (!ManagementBot.validId(id)) return null;
    return ManagementBotChat(
      id: id! as String,
      title: record['title'] is String ? record['title']! as String : '',
      provider: record['provider'] as String?,
      revision: record['revision'] is int ? record['revision']! as int : 0,
      archived: record['archived'] == true,
      pinned: record['pinned'] == true,
      phase: live['phase'] is String ? live['phase']! as String : 'stopped',
      pendingApprovals: live['pendingApprovals'] is int
          ? live['pendingApprovals']! as int
          : 0,
      updatedAt: record['updatedAt'] is String
          ? record['updatedAt']! as String
          : '',
    );
  }

  final String id;
  final String title;
  final String? provider;
  final int revision;
  final bool archived;
  final bool pinned;
  final String phase;
  final int pendingApprovals;
  final String updatedAt;

  ManagementBotPresence get presence => pendingApprovals > 0
      ? ManagementBotPresence.needsYou
      : const {'queued', 'running', 'cancelling'}.contains(phase)
      ? ManagementBotPresence.working
      : ManagementBotPresence.idle;

  @override
  bool operator ==(Object other) =>
      other is ManagementBotChat &&
      other.id == id &&
      other.title == title &&
      other.provider == provider &&
      other.revision == revision &&
      other.archived == archived &&
      other.pinned == pinned &&
      other.phase == phase &&
      other.pendingApprovals == pendingApprovals &&
      other.updatedAt == updatedAt;

  @override
  int get hashCode => Object.hash(id, revision, phase, pendingApprovals);
}

/// The loudest state of all chats, so a waiting chat is never hidden behind
/// an idle Home.
ManagementBotPresence managementBotPresence(
  ManagementBot bot,
  Map<String, ManagementBotChat> chats,
) {
  var result = ManagementBotPresence.idle;
  for (final id in bot.sessionIds) {
    final next = chats[id]?.presence;
    if (next != null && next.index > result.index) result = next;
  }
  return result;
}

String _lastActivity(ManagementBot bot, Map<String, ManagementBotChat> chats) {
  var latest = '';
  for (final id in bot.sessionIds) {
    final at = chats[id]?.updatedAt ?? '';
    if (at.compareTo(latest) > 0) latest = at;
  }
  return latest;
}

/// Pinned Bots come first in every order. Search also matches chat titles.
List<ManagementBot> listManagementBots(
  List<ManagementBot> bots,
  Map<String, ManagementBotChat> chats, {
  required ManagementBotSort sort,
  bool showArchived = false,
  String query = '',
}) {
  final needle = query.trim().toLowerCase();
  final rows = [
    for (final (index, bot) in bots.indexed)
      if ((showArchived || !bot.archived) &&
          (needle.isEmpty ||
              bot.name.toLowerCase().contains(needle) ||
              bot.sessionIds.any(
                (id) =>
                    chats[id]?.title.toLowerCase().contains(needle) ?? false,
              )))
        (index: index, bot: bot),
  ];
  rows.sort((a, b) {
    if (a.bot.archived != b.bot.archived) return a.bot.archived ? 1 : -1;
    if (a.bot.pinned != b.bot.pinned) return a.bot.pinned ? -1 : 1;
    final order = switch (sort) {
      ManagementBotSort.manual => 0,
      ManagementBotSort.name => a.bot.name.toLowerCase().compareTo(
        b.bot.name.toLowerCase(),
      ),
      ManagementBotSort.smart => _smartOrder(a.bot, b.bot, chats),
    };
    return order != 0 ? order : a.index.compareTo(b.index);
  });
  return [for (final row in rows) row.bot];
}

int _smartOrder(
  ManagementBot a,
  ManagementBot b,
  Map<String, ManagementBotChat> chats,
) {
  bool waits(ManagementBot bot) =>
      managementBotPresence(bot, chats) == ManagementBotPresence.needsYou;
  if (waits(a) != waits(b)) return waits(a) ? -1 : 1;
  return _lastActivity(b, chats).compareTo(_lastActivity(a, chats));
}
