import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_adapter_labels.dart';
import 'management_chat_name.dart';
import 'management_colors.dart';
import 'management_localizations.dart';
import 'management_room_entrance.dart';
import 'management_rooms_controller.dart';

/// The list of management sessions beside a conversation, or above it when
/// the panel is narrow.
class ManagementChatSidebar extends StatelessWidget {
  const ManagementChatSidebar({
    super.key,
    required this.compact,
    required this.search,
    required this.sessions,
    required this.waitedFirst,
    required this.waiting,
    required this.rooms,
    required this.sessionMenu,
    required this.inRoom,
    required this.sessionId,
    required this.touch,
    required this.onCreate,
    required this.onSearchChanged,
    required this.onClearSearch,
    required this.onChosen,
    required this.openRoom,
    required this.onSelect,
    required this.onRowMenu,
    required this.sessionLabel,
    required this.phaseLabel,
  });

  final bool compact;
  final TextEditingController search;
  final List<ManagementJson> sessions;
  final Set<String> waitedFirst;
  final Map<String, ({int pending, int results})> waiting;
  final ManagementRoomsController? rooms;
  final Widget sessionMenu;
  final bool inRoom;
  final String? sessionId;
  final bool touch;
  final VoidCallback? onCreate;
  final VoidCallback onSearchChanged;
  final VoidCallback onClearSearch;
  final ValueChanged<String?>? onChosen;
  final ValueChanged<String?> openRoom;
  final ValueChanged<String> onSelect;
  final void Function(String id, Offset position) onRowMenu;
  final String Function(ManagementJson row) sessionLabel;
  final String Function(String? phase) phaseLabel;

  @override
  Widget build(BuildContext context) {
    final query = search.text.toLowerCase().trim();
    final rows = sessions.where((row) {
      final record = managementJson(row['record']);
      return "${managementChatName(context, row)} ${record['title']} ${managementProviderName(record['provider'])} ${record['provider']} ${record['id']}"
          .toLowerCase()
          .contains(query);
    }).toList();
    if (compact && waitedFirst.isNotEmpty) {
      bool first(ManagementJson row) =>
          waitedFirst.contains(managementJson(row['record'])['id']);
      rows.replaceRange(0, rows.length, [
        ...rows.where(first),
        ...rows.where((row) => !first(row)),
      ]);
    }
    return SizedBox(
      width: compact ? double.infinity : 222,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (!compact)
            Padding(
              padding: const EdgeInsets.only(left: 10, right: 4),
              child: Row(
                children: [
                  const Expanded(
                    child: ManagementText(
                      'Sessions',
                      style: TextStyle(fontWeight: FontWeight.w600),
                    ),
                  ),
                  IconButton(
                    tooltip: managementText(context, 'New session'),
                    onPressed: onCreate,
                    icon: const Icon(Icons.add, size: 18),
                  ),
                  sessionMenu,
                ],
              ),
            ),
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 8),
            child: TextField(
              controller: search,
              onChanged: (_) => onSearchChanged(),
              autofocus: compact && !touch,
              decoration: InputDecoration(
                prefixIcon: const Icon(Icons.search, size: 18),
                suffixIcon: search.text.isEmpty
                    ? null
                    : IconButton(
                        tooltip: managementText(context, 'Clear search'),
                        icon: const Icon(Icons.close, size: 16),
                        onPressed: onClearSearch,
                      ),
                hintText: managementText(context, 'Search sessions'),
                isDense: true,
              ),
            ),
          ),
          if (rooms case final rooms?)
            ManagementRoomEntrance(
              controller: rooms,
              query: query,
              onOpen: () {
                onChosen?.call(null);
                openRoom(rooms.project ?? '');
              },
            ),
          Padding(
            padding: const EdgeInsets.fromLTRB(12, 6, 12, 2),
            child: Text(
              managementText(
                context,
                query.isEmpty
                    ? '{count} sessions'
                    : '{count} of {total} sessions',
                {'count': rows.length, 'total': sessions.length},
              ),
              style: Theme.of(context).textTheme.labelSmall,
            ),
          ),
          Expanded(
            child: rows.isEmpty
                ? Center(
                    child: ManagementText(
                      query.isEmpty
                          ? 'No sessions yet'
                          : 'No matching sessions',
                    ),
                  )
                : ListView.builder(
                    // Choosing a conversation may build another panel.
                    key: PageStorageKey(
                      'management-sessions${compact ? '-compact' : ''}',
                    ),
                    padding: const EdgeInsets.symmetric(vertical: 6),
                    itemCount: rows.length,
                    itemBuilder: (context, index) {
                      final row = rows[index];
                      final record = managementJson(row['record']);
                      final live = managementJson(row['live']);
                      final id = record['id'] as String;
                      final pending = live['pendingApprovals'] as int? ?? 0;
                      final waits = waiting[id];
                      return GestureDetector(
                        behavior: HitTestBehavior.opaque,
                        onSecondaryTapDown: (details) =>
                            onRowMenu(id, details.globalPosition),
                        onLongPressStart: (details) =>
                            onRowMenu(id, details.globalPosition),
                        child: ListTile(
                          dense: true,
                          selected: !inRoom && id == sessionId,
                          selectedTileColor: Theme.of(context)
                              .colorScheme
                              .secondaryContainer,
                          shape: RoundedRectangleBorder(
                            borderRadius: BorderRadius.circular(8),
                          ),
                          key: ValueKey(id),
                          title: Row(
                            children: [
                              if (record['pinned'] == true)
                                Padding(
                                  padding: const EdgeInsets.only(right: 4),
                                  child: Icon(
                                    Icons.push_pin,
                                    size: 13,
                                    semanticLabel: managementText(
                                      context,
                                      'Pinned',
                                    ),
                                  ),
                                ),
                              Flexible(
                                child: Text(
                                  waits != null
                                      ? managementChatName(context, row)
                                      : sessionLabel(row),
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                ),
                              ),
                            ],
                          ),
                          subtitle: Text(
                            "${managementRowBot(row)['home'] == true ? '${managementText(context, 'Home Chat')} · ' : ''}${managementProviderName(record['provider'])} · ${managementText(context, phaseLabel(live['phase']?.toString()))}${record['archived'] == true ? ' · ${managementText(context, 'archived')}' : ''}",
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                          ),
                          trailing: waits != null
                              ? Text(
                                  waits.pending > 0
                                      ? managementText(
                                          context,
                                          '{count} waiting',
                                          {'count': waits.pending},
                                        )
                                      : managementText(
                                          context,
                                          '{count} new results',
                                          {'count': waits.results},
                                        ),
                                  key: ValueKey(('waiting', id)),
                                  style: Theme.of(context).textTheme.labelSmall
                                      ?.copyWith(
                                        color: ManagementColors.waiting,
                                      ),
                                )
                              : pending > 0
                              ? Icon(
                                  Icons.notification_important_outlined,
                                  size: 16,
                                  color: Theme.of(context).colorScheme.error,
                                )
                              : null,
                          onTap: () => onSelect(id),
                        ),
                      );
                    },
                  ),
          ),
        ],
      ),
    );
  }
}
