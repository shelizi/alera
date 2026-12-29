import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_localizations.dart';

/// Why the program of the vendor cannot be used, as the Host found it.
class ManagementNativeProblem extends StatelessWidget {
  const ManagementNativeProblem({
    super.key,
    required this.problem,
    required this.agent,
    this.usesAdapter = false,
  });
  final ManagementJson problem;

  /// The name people know it by.
  final String agent;

  /// A chat that goes on through the ACP adapter instead.
  final bool usesAdapter;

  /// Null where the Host is older or nothing is wrong.
  static ManagementJson? of(Object? row) => switch (row) {
    {'nativeProblem': final Map<Object?, Object?> problem} => managementJson(
      problem,
    ),
    _ => null,
  };

  /// The Host asks the program again, so the list may change by itself.
  static bool passing(Object? row) => of(row)?['problem'] == 'unanswered';

  @override
  Widget build(BuildContext context) {
    final kind = problem['problem'];
    final command = problem['command'];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        if (usesAdapter)
          const ManagementText(
            'This chat uses the ACP adapter, which may offer fewer models and options.',
          ),
        ManagementText(
          switch (kind) {
            'outdated' => '{agent} {found} is too old. Version {needed} or newer is needed.',
            'missing' => '{agent} was not found on this computer.',
            'broken' => '{agent} is installed but does not start.',
            _ => '{agent} did not say its version in time. Alera asks it again by itself.',
          },
          values: {
            'agent': agent,
            'found': '${problem['found'] ?? ''}',
            'needed': '${problem['needed'] ?? ''}',
          },
        ),
        if (command is String)
          SelectableText(
            managementText(
              context,
              switch (kind) {
                'outdated' => 'Update it with: {command}',
                'broken' => 'Install it again with: {command}',
                _ => 'Install it with: {command}',
              },
              {'command': command},
            ),
          ),
        if (usesAdapter)
          const ManagementText(
            'This chat keeps its adapter. A new chat connects directly once this is fixed.',
          ),
      ],
    );
  }
}
