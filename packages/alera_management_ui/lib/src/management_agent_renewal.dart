import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_localizations.dart';
import 'management_rooms_controller.dart';

const _modes = {
  'auto': 'Renew Automatically',
  'remind': 'Only Mark',
  'off': 'Never Renew',
};

const _reasons = {
  'expired': 'cache expired',
  'compactions': 'compacted many times',
  'jobs': 'many jobs',
  'age': 'open too long',
};

/// The lines of a worker's card about its conversation.
List<String> managementRenewalNotes(
  BuildContext context,
  ManagementAgentRenewal? renewal,
) {
  if (renewal == null) return const [];
  String words(String? reason) =>
      managementText(context, _reasons[reason] ?? 'open too long');
  return [
    if (renewal.renewedReason case final reason?)
      managementText(context, 'Continued in a new conversation ({reason})', {
        'reason': words(reason),
      }),
    ...switch (renewal.state) {
      'afterDone' => [
        managementText(
          context,
          'Cache expired. It gets a new conversation after this work is done.',
        ),
      ],
      'due' => [
        managementText(
          context,
          'New conversation before the next work ({reason})',
          {'reason': words(renewal.reason)},
        ),
      ],
      'expiring' => [managementText(context, 'Cache ends soon')],
      _ => const <String>[],
    },
  ];
}

/// The advanced part of the dispatch settings. Each choice is saved at once.
class ManagementAgentRenewalChoices extends StatelessWidget {
  const ManagementAgentRenewalChoices({super.key, required this.rooms});
  final ManagementRoomsController rooms;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: rooms,
    builder: (context, _) {
      final renewal = rooms.lead?.agentRenewal;
      if (renewal == null) return const SizedBox.shrink();
      void set(String what, String value) {
        unawaited(rooms.setAgentRenewal(what, value));
      }

      Widget choice(String what, String label, int value, List<int> offered) =>
          ListTile(
            contentPadding: EdgeInsets.zero,
            title: ManagementText(label),
            trailing: DropdownButton<int>(
              key: Key('management-agent-renewal-$what'),
              value: value,
              items: [
                for (final each in {...offered, value}.toList()..sort())
                  DropdownMenuItem(
                    value: each,
                    child: each == 0
                        ? const ManagementText('No Limit')
                        : Text('$each'),
                  ),
              ],
              onChanged: (chosen) {
                if (chosen != null) set(what, '$chosen');
              },
            ),
          );
      return ExpansionTile(
        key: const Key('management-agent-renewal'),
        tilePadding: EdgeInsets.zero,
        title: const ManagementText('Advanced'),
        children: [
          ListTile(
            contentPadding: EdgeInsets.zero,
            title: const ManagementText('Renew Long Agent Conversations'),
            subtitle: const ManagementText(
              'Before new work, an Agent goes on in a new conversation in the same tab. Unfinished work always keeps its conversation.',
            ),
            trailing: DropdownButton<String>(
              key: const Key('management-agent-renewal-mode'),
              value: _modes.containsKey(renewal.mode) ? renewal.mode : 'auto',
              items: [
                for (final MapEntry(:key, :value) in _modes.entries)
                  DropdownMenuItem(value: key, child: ManagementText(value)),
              ],
              onChanged: (mode) {
                if (mode != null) set('mode', mode);
              },
            ),
          ),
          choice(
            'contentTokens',
            'Expired Conversation Limit (Tokens)',
            renewal.contentTokens,
            const [0, 50000, 100000, 150000, 200000],
          ),
          choice('compactions', 'Compaction Limit', renewal.compactions, const [
            0,
            3,
            6,
            10,
            20,
          ]),
          choice('jobs', 'Job Limit', renewal.jobs, const [0, 4, 8, 12, 20]),
          choice('hours', 'Hour Limit', renewal.hours, const [
            0,
            12,
            24,
            48,
            72,
          ]),
        ],
      );
    },
  );
}
