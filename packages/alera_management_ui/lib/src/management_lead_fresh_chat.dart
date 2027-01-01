import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_localizations.dart';
import 'management_rooms_controller.dart';

const _waits = {
  'busy': 'the lead to finish its work',
  'reports': 'unchecked reports',
  'messages': 'messages that are on their way',
  'approval': 'an approval',
  'recentUser': 'ten quiet minutes after your message',
  'notFull': 'a nearly full context',
  'dailyLimit': 'the next day',
};

const _modes = {
  'remind': 'Ask First',
  'auto': 'Renew Automatically',
  'off': 'Never Renew',
};

String _reasons(BuildContext context, List<String> waits) => [
  for (final wait in waits)
    if (_waits[wait] case final words?) managementText(context, words),
].join(', ');

Widget _why(ManagementFreshChat fresh) => fresh.dueKind == 'growth'
    ? ManagementText(
        'After compaction it still holds {percent}% of what it began with.',
        values: {'percent': fresh.dueValue},
      )
    : ManagementText(
        'This conversation was compacted {count} times.',
        values: {'count': fresh.dueValue},
      );

/// Shown in the group chat from the time a new conversation is due.
class ManagementFreshChatCard extends StatelessWidget {
  const ManagementFreshChatCard({
    super.key,
    required this.rooms,
    required this.canControl,
  });
  final ManagementRoomsController rooms;
  final bool canControl;

  @override
  Widget build(BuildContext context) {
    final fresh = rooms.lead?.freshChat;
    if (fresh == null || fresh.dueKind == null) return const SizedBox.shrink();
    final waits = fresh.approved || fresh.mode == 'auto'
        ? fresh.waitsFor
        : fresh.blockedNow;
    void set(String what, String value) {
      unawaited(rooms.setFreshChat(what, value));
    }

    return Card(
      key: const Key('management-fresh-chat-card'),
      margin: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: 8,
          children: [
            const ManagementText("Renew the Lead's Conversation"),
            _why(fresh),
            if (fresh.approved)
              const ManagementText(
                'Agreed. Alera renews it once the context is nearly full.',
              ),
            if (waits.isNotEmpty)
              ManagementText(
                'It waits for: {reasons}',
                values: {'reasons': _reasons(context, waits)},
                style: Theme.of(context).textTheme.bodySmall,
              ),
            if (canControl)
              Wrap(
                spacing: 8,
                runSpacing: 4,
                children: [
                  if (fresh.mode == 'remind')
                    OutlinedButton(
                      key: const Key('management-fresh-chat-agree'),
                      onPressed: () =>
                          set('approve', fresh.approved ? 'no' : 'yes'),
                      child: ManagementText(
                        fresh.approved ? 'Withdraw Agreement' : 'Agree',
                      ),
                    ),
                  FilledButton(
                    key: const Key('management-fresh-chat-now'),
                    onPressed: fresh.blockedNow.isEmpty
                        ? () => set('renew', 'now')
                        : null,
                    child: const ManagementText('Renew Now'),
                  ),
                ],
              ),
          ],
        ),
      ),
    );
  }
}

/// Part of the lead's settings. Each choice is saved at once.
class ManagementFreshChatSettings extends StatelessWidget {
  const ManagementFreshChatSettings({super.key, required this.rooms});
  final ManagementRoomsController rooms;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: rooms,
    builder: (context, _) {
      final fresh = rooms.lead?.freshChat;
      if (fresh == null) return const SizedBox.shrink();
      Widget choice(String what, String label, int value, List<int> offered) =>
          ListTile(
            contentPadding: EdgeInsets.zero,
            title: ManagementText(label),
            trailing: DropdownButton<int>(
              key: Key('management-fresh-chat-$what'),
              value: value,
              items: [
                for (final each in {...offered, value}.toList()..sort())
                  DropdownMenuItem(value: each, child: Text('$each')),
              ],
              onChanged: (chosen) {
                if (chosen != null) {
                  unawaited(rooms.setFreshChat(what, '$chosen'));
                }
              },
            ),
          );
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          ListTile(
            contentPadding: EdgeInsets.zero,
            title: const ManagementText("Renew the Lead's Conversation"),
            subtitle: const ManagementText(
              'The lead goes on in a new conversation of its Agent in the same chat. Your rules and the open work are passed on.',
            ),
            trailing: DropdownButton<String>(
              key: const Key('management-fresh-chat-mode'),
              value: _modes.containsKey(fresh.mode) ? fresh.mode : 'remind',
              items: [
                for (final MapEntry(:key, :value) in _modes.entries)
                  DropdownMenuItem(value: key, child: ManagementText(value)),
              ],
              onChanged: (mode) {
                if (mode != null) unawaited(rooms.setFreshChat('mode', mode));
              },
            ),
          ),
          choice(
            'compactions',
            'Compactions Before It Is Due',
            fresh.compactions,
            const [5, 10, 20, 30, 50],
          ),
          choice(
            'growthPercent',
            'Growth After Compaction (%)',
            fresh.growthPercent,
            const [125, 150, 200, 300],
          ),
          choice('fillPercent', 'Nearly Full at (%)', fresh.fillPercent, const [
            70,
            80,
            85,
            90,
            95,
          ]),
          ManagementText(
            'Compactions so far: {count}',
            values: {'count': fresh.count},
          ),
          if (fresh.dueKind != null) _why(fresh),
          if (fresh.blockedNow.isNotEmpty)
            ManagementText(
              'It waits for: {reasons}',
              values: {'reasons': _reasons(context, fresh.blockedNow)},
            ),
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: TextButton(
              key: const Key('management-fresh-chat-renew'),
              onPressed: fresh.blockedNow.isEmpty
                  ? () => unawaited(rooms.setFreshChat('renew', 'now'))
                  : null,
              child: const ManagementText('Renew Now'),
            ),
          ),
        ],
      );
    },
  );
}
