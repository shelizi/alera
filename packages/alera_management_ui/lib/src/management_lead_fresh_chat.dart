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
  'retryLater': 'a while after the failed attempt',
  'stopped': 'you, after repeated failures',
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
        'After compaction it is still {percent}% larger than at the start.',
        values: {'percent': fresh.dueValue - 100},
      )
    : ManagementText(
        'This conversation was compacted {count} times.',
        values: {'count': fresh.dueValue},
      );

Widget _failure(BuildContext context, ManagementFreshChat fresh) {
  final style = TextStyle(color: Theme.of(context).colorScheme.error);
  return Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      if (fresh.failure case final failure?) ...[
        ManagementText('The last attempt failed.', style: style),
        ManagementText(failure, style: style),
      ],
      if (fresh.stopped)
        ManagementText(
          'Alera stopped trying. Press Renew Now to try again.',
          style: style,
        ),
    ],
  );
}

/// Shown in the group chat from the time a new conversation is due. It can be
/// folded to one line, and starts so on a phone.
class ManagementFreshChatCard extends StatelessWidget {
  const ManagementFreshChatCard({
    super.key,
    required this.rooms,
    required this.canControl,
    this.touch = false,
  });
  final ManagementRoomsController rooms;
  final bool canControl;
  final bool touch;

  @override
  Widget build(BuildContext context) {
    final fresh = rooms.lead?.freshChat;
    if (fresh == null || (fresh.dueKind == null && fresh.failure == null)) {
      return const SizedBox.shrink();
    }
    final waits = fresh.approved || fresh.mode == 'auto'
        ? fresh.waitsFor
        : fresh.blockedNow;
    final open = rooms.freshCardOpen ?? !touch;
    final free = !rooms.freshChatBusy;
    void set(String what, String value) {
      unawaited(rooms.setFreshChat(what, value));
    }

    return Card(
      key: const Key('management-fresh-chat-card'),
      margin: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: 8,
          children: [
            Row(
              children: [
                const Expanded(
                  child: ManagementText(
                    "Renew the Lead's Conversation",
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
                IconButton(
                  key: const Key('management-fresh-chat-fold'),
                  tooltip: managementText(context, open ? 'Fold' : 'Unfold'),
                  onPressed: () => rooms.freshCardOpen = !open,
                  icon: Icon(
                    open ? Icons.expand_more : Icons.chevron_right,
                    size: 18,
                  ),
                ),
              ],
            ),
            if (open) ...[
              if (fresh.dueKind != null) _why(fresh),
              if (fresh.approved)
                const ManagementText(
                  'Agreed. Alera renews it once the context is nearly full.',
                )
              else if (fresh.mode == 'remind')
                const ManagementText(
                  'If you agree, it is renewed once the context is nearly full, not right away.',
                ),
              if (waits.isNotEmpty)
                ManagementText(
                  'It waits for: {reasons}',
                  values: {'reasons': _reasons(context, waits)},
                  style: Theme.of(context).textTheme.bodySmall,
                ),
              _failure(context, fresh),
              if (canControl)
                Wrap(
                  spacing: 8,
                  runSpacing: 4,
                  children: [
                    if (fresh.mode == 'remind')
                      OutlinedButton(
                        key: const Key('management-fresh-chat-agree'),
                        onPressed: free
                            ? () =>
                                  set('approve', fresh.approved ? 'no' : 'yes')
                            : null,
                        child: ManagementText(
                          fresh.approved ? 'Withdraw Agreement' : 'Agree',
                        ),
                      ),
                    FilledButton(
                      key: const Key('management-fresh-chat-now'),
                      onPressed: free && fresh.blockedNow.isEmpty
                          ? () => set('renew', 'now')
                          : null,
                      child: const ManagementText('Renew Now'),
                    ),
                  ],
                ),
            ],
          ],
        ),
      ),
    );
  }
}

/// Part of the lead's settings. Each choice is saved at once.
class ManagementFreshChatSettings extends StatelessWidget {
  const ManagementFreshChatSettings({
    super.key,
    required this.rooms,
    required this.onSource,
  });
  final ManagementRoomsController rooms;

  /// Opens the message a rule comes from.
  final void Function(String message) onSource;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: rooms,
    builder: (context, _) {
      final fresh = rooms.lead?.freshChat;
      if (fresh == null) return const SizedBox.shrink();
      final free = !rooms.freshChatBusy;
      // `shift` is what the Host counts on top of the number shown.
      Widget choice(
        String what,
        String label,
        int value,
        List<int> offered, {
        int shift = 0,
      }) => ListTile(
        contentPadding: EdgeInsets.zero,
        title: ManagementText(label),
        trailing: DropdownButton<int>(
          key: Key('management-fresh-chat-$what'),
          value: value - shift,
          items: [
            for (final each in {...offered, value - shift}.toList()..sort())
              DropdownMenuItem(value: each, child: Text('$each')),
          ],
          onChanged: free
              ? (chosen) {
                  if (chosen != null) {
                    unawaited(rooms.setFreshChat(what, '${chosen + shift}'));
                  }
                }
              : null,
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
              onChanged: free
                  ? (mode) {
                      if (mode != null) {
                        unawaited(rooms.setFreshChat('mode', mode));
                      }
                    }
                  : null,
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
            'Renew When This Much Larger After Compaction (%)',
            fresh.growthPercent,
            const [25, 50, 100, 200],
            shift: 100,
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
          _failure(context, fresh),
          if (rooms.error case final error?)
            ManagementText(
              error,
              style: TextStyle(color: Theme.of(context).colorScheme.error),
            ),
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: TextButton(
              key: const Key('management-fresh-chat-renew'),
              onPressed: free && fresh.blockedNow.isEmpty
                  ? () => unawaited(rooms.setFreshChat('renew', 'now'))
                  : null,
              child: const ManagementText('Renew Now'),
            ),
          ),
          const Divider(),
          const ManagementText('Standing Rules'),
          if (fresh.rules.isEmpty)
            const ManagementText('The lead has recorded no rules yet.'),
          for (final rule in fresh.rules)
            ListTile(
              key: Key('management-lead-rule-${rule.id}'),
              contentPadding: EdgeInsets.zero,
              title: Text(rule.text),
              subtitle: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    [
                      rule.topic,
                      if (rule.createdAt case final at?)
                        MaterialLocalizations.of(context)
                            .formatShortDate(at.toLocal()),
                    ].join(' · '),
                  ),
                  TextButton(
                    key: Key('management-lead-rule-source-${rule.id}'),
                    onPressed: () => onSource(rule.sourceMessageId),
                    child: const ManagementText('Source Message'),
                  ),
                ],
              ),
              trailing: TextButton(
                key: Key('management-lead-rule-off-${rule.id}'),
                onPressed: free
                    ? () => unawaited(rooms.setFreshChat('retireRule', rule.id))
                    : null,
                child: const ManagementText('Disable'),
              ),
            ),
        ],
      );
    },
  );
}
