import 'dart:convert';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_localizations.dart';
import 'management_permission_card.dart';

/// Keep a placeholder (rather than silently hiding a potentially pending
/// operation); incomplete identities never receive mutation controls.
List<ManagementJson> managementReviewRows(Object? value) {
  if (value == null) return const [];
  if (value is! List) return const [<String, Object?>{}];
  return [
    for (final row in value)
      if (row is Map && row.keys.every((key) => key is String))
        managementJson(row)
      else
        const <String, Object?>{},
  ];
}

String managementActionTitle(Object? kind) => switch (kind) {
  'settings' => 'Review settings changes',
  'openTerminal' => 'Open Terminal',
  'resumeSession' => 'Resume Agent session',
  'agentMessage' => 'Review Agent instruction',
  'startWorker' => 'Start an Agent for a task',
  'terminalInput' => 'Review Terminal input',
  _ => 'Management action',
};

Widget managementInvalidReviewCard() => const Card(
  child: Padding(
    padding: EdgeInsets.all(10),
    child: ManagementText(
      'Unsupported action. Update the client before approving.',
    ),
  ),
);

Widget buildManagementReviewCard(
  BuildContext context, {
  required ManagementJson receipt,
  required ManagementScope scope,
  required bool canDecide,
  required void Function(
    ManagementScope scope,
    String turnId,
    String actionId,
    bool approve,
  )
  onDecide,
}) {
  try {
    return _buildReviewCard(
      context,
      receipt: receipt,
      scope: scope,
      canDecide: canDecide,
      onDecide: onDecide,
    );
  } on FormatException {
    return managementInvalidReviewCard();
  } on TypeError {
    return managementInvalidReviewCard();
  }
}

Widget _buildReviewCard(
  BuildContext context, {
  required ManagementJson receipt,
  required ManagementScope scope,
  required bool canDecide,
  required void Function(
    ManagementScope scope,
    String turnId,
    String actionId,
    bool approve,
  )
  onDecide,
}) {
  if (receipt['action'] is! Map ||
      receipt['actionId'] is! String ||
      receipt['turnId'] is! String) {
    return managementInvalidReviewCard();
  }
  final action = managementJson(receipt['action']);
  final status = receipt['status']?.toString() ?? '';
  final pending = status == 'pendingApproval';
  final actionId = receipt['actionId'] as String;
  final turnId = receipt['turnId'] as String;
  final kind = action['kind'];
  // OpenTerminal and Settings use top-level workspace and changes,
  // respectively. Session and input actions have a target.
  final targetDetails = action['target'] is Map
      ? managementJson(action['target'])
      : const <String, Object?>{};
  final target =
      kind == 'resumeSession' ||
          kind == 'agentMessage' ||
          kind == 'startWorker' ||
          kind == 'terminalInput'
      ? targetDetails
      : action;
  final workspace = target['workspace'] is Map
      ? managementJson(target['workspace'])
      : const <String, Object?>{};
  final changes = action['changes'];
  final completeTarget =
      workspace['name'] is String && workspace['path'] is String;
  final completeSettings =
      changes is List &&
      changes.isNotEmpty &&
      changes.every((change) => change is Map && change['path'] is String);
  final completeMessage =
      kind != 'agentMessage' ||
      (action['text'] is String &&
          (action['text'] as String).isNotEmpty &&
          utf8.encode(action['text'] as String).length <= 4096 &&
          targetDetails['sessionId'] is String &&
          targetDetails['tabId'] is String &&
          targetDetails['sessionInstanceId'] is int &&
          targetDetails['conversationId'] is String &&
          targetDetails['stateStartedAt'] is String &&
          targetDetails['provider'] is String);
  final completeWorker =
      kind != 'startWorker' ||
      (action['text'] is String &&
          (action['text'] as String).trim().isNotEmpty &&
          targetDetails['provider'] is String &&
          targetDetails['profileName'] is String);
  final mode = action['mode'];
  final terminalText = action['text'];
  final completeTerminal =
      kind != 'terminalInput' ||
      (terminalText is String &&
          utf8.encode(terminalText).length <= 4096 &&
          !terminalText.runes.any(
            (rune) => rune < 32 || (rune >= 127 && rune <= 159),
          ) &&
          const ['type', 'submit', 'interrupt'].contains(mode) &&
          (mode != 'type' || terminalText.isNotEmpty) &&
          (mode != 'interrupt' || terminalText.isEmpty) &&
          targetDetails['sessionId'] is String &&
          targetDetails['tabId'] is String &&
          targetDetails['sessionInstanceId'] is int);
  final known =
      [
        'settings',
        'openTerminal',
        'resumeSession',
        'agentMessage',
        'startWorker',
        'terminalInput',
      ].contains(kind) &&
      completeMessage &&
      completeWorker &&
      completeTerminal &&
      (kind == 'settings' ? completeSettings : completeTarget);
  final children = <Widget>[
    ManagementText(
      managementActionTitle(kind),
      style: const TextStyle(fontWeight: FontWeight.w600),
    ),
  ];
  if (kind == 'settings' && known) {
    for (final change in managementItems(changes)) {
      children.add(
        Padding(
          padding: const EdgeInsets.symmetric(vertical: 4),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                change['path'].toString(),
                style: const TextStyle(fontWeight: FontWeight.w500),
              ),
              SelectableText(
                '${change['expectedValue']}  →  ${change['value']}',
              ),
            ],
          ),
        ),
      );
    }
  } else if (known) {
    children.add(SelectableText('${workspace['name']} · ${workspace['path']}'));
    if (kind == 'resumeSession') {
      children.add(
        SelectableText(
          '${target['provider']} / ${target['accountLabel'] ?? target['accountId']}\n${target['profileName']}\n${target['providerSessionId']}\n${managementText(context, 'Account ID: {id}', {'id': target['accountId']})}',
        ),
      );
    }
  }
  if (known && kind == 'agentMessage') {
    children.addAll([
      SelectableText(
        '${targetDetails['provider']} · ${targetDetails['tabId']}\n${managementText(context, 'Session: {id}', {'id': targetDetails['sessionId']})}\n${managementText(context, 'PTY instance: {id}', {'id': targetDetails['sessionInstanceId']})}\n${managementText(context, 'Conversation: {id}', {'id': targetDetails['conversationId']})}\n${managementText(context, 'Status since: {time}', {'time': targetDetails['stateStartedAt']})}',
      ),
      const ManagementText('Exact instruction (submit once):'),
      SelectableText(action['text'] as String),
      const ManagementText(
        'A delivered receipt does not confirm Agent task completion.',
      ),
    ]);
  }
  if (known && kind == 'startWorker') {
    children.addAll([
      SelectableText(
        '${targetDetails['profileName']} · ${targetDetails['provider']}',
      ),
      if (targetDetails['model'] case final String model)
        SelectableText(
          managementText(context, 'Model: {name}', {'name': model}),
        ),
      if (targetDetails['effort'] case final String effort)
        SelectableText(
          managementText(context, 'Thinking level: {name}', {'name': effort}),
        ),
      const ManagementText('Task (sent once):'),
      SelectableText(action['text'] as String),
      if (action['dispatchInstructions'] case final String instructions
          when instructions.trim().isNotEmpty) ...[
        const SizedBox(height: 6),
        const ManagementText(
          'Project dispatch instructions:',
          style: TextStyle(fontWeight: FontWeight.w500),
        ),
        SelectableText(instructions),
      ],
      const ManagementText(
        'A delivered receipt does not confirm Agent task completion.',
      ),
    ]);
  }
  if (known && kind == 'terminalInput') {
    children.addAll([
      SelectableText(
        "${targetDetails['provider'] ?? 'Terminal'} · ${targetDetails['tabId']}\n${managementText(context, 'Session: {id}', {'id': targetDetails['sessionId']})}\n${managementText(context, 'PTY instance: {id}', {'id': targetDetails['sessionInstanceId']})}",
      ),
      ManagementText(switch (mode) {
        'type' => 'Type text without Enter',
        'submit' => 'Submit with Enter',
        _ => 'Interrupt Terminal',
      }, style: const TextStyle(fontWeight: FontWeight.w600)),
      if ((terminalText as String).isNotEmpty) SelectableText(terminalText),
      const ManagementText(
        'A delivered receipt does not confirm Agent task completion.',
      ),
    ]);
  }
  if (!known) {
    children.add(
      const ManagementText(
        'Unsupported action. Update the client before approving.',
      ),
    );
  }
  children.add(
    Text(
      pending
          ? managementText(
              context,
              'Pending approval · expires in {seconds}s',
              {'seconds': receipt['expiresInSeconds']},
            )
          : managementText(context, status),
    ),
  );
  final result = receipt['result'];
  if (result is Map && result['message'] is String) {
    children.add(Text(result['message'] as String));
  }
  if (result is Map && result['note'] is String) {
    children.add(Text(result['note'] as String));
  }
  if (pending) {
    children.add(
      Row(
        mainAxisAlignment: MainAxisAlignment.end,
        children: [
          TextButton(
            onPressed: !canDecide
                ? null
                : () => onDecide(scope, turnId, actionId, false),
            child: const ManagementText('Decline'),
          ),
          const SizedBox(width: 8),
          FilledButton(
            onPressed: !canDecide || !known
                ? null
                : () => onDecide(scope, turnId, actionId, true),
            child: const ManagementText('Approve'),
          ),
        ],
      ),
    );
  }
  return Card(
    child: Padding(
      padding: const EdgeInsets.all(10),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: children,
      ),
    ),
  );
}

Widget buildManagementPermissionCard({
  required ManagementJson permission,
  required ManagementScope scope,
  required String turn,
  required bool enabled,
  required bool touch,
  required void Function(
    ManagementScope scope,
    String turn,
    String key,
    String? option,
  )
  onAnswer,
}) {
  try {
    final key = permission['key'];
    if (permission['params'] is! Map || key is! String || key.isEmpty) {
      return managementInvalidReviewCard();
    }
    return ManagementPermissionCard(
      key: ValueKey('permission-$key'),
      permission: permission,
      enabled: enabled,
      touch: touch,
      onAnswer: (option) => onAnswer(scope, turn, key, option),
    );
  } on FormatException {
    return managementInvalidReviewCard();
  } on TypeError {
    return managementInvalidReviewCard();
  } on JsonUnsupportedObjectError {
    return managementInvalidReviewCard();
  }
}
