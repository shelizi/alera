import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_localizations.dart';
import 'management_rooms_controller.dart';

/// Asks before something that interrupts the other computer or takes its turn.
Future<bool> confirmManagementPeerOrder(
  BuildContext context, {
  required String title,
  required List<String> lines,
  required String action,
  Map<String, Object?> values = const {},
  bool touch = false,
}) async {
  final locale = managementLocale(context);
  final theme = Theme.of(context);
  final button = TextButton.styleFrom(minimumSize: Size(64, touch ? 44 : 36));
  final agreed = await showDialog<bool>(
    context: context,
    builder: (context) => ManagementLocaleScope(
      locale: locale,
      child: Theme(
        data: theme,
        child: AlertDialog(
          scrollable: true,
          title: ManagementText(title, values: values),
          content: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 420),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: 8,
              children: [
                for (final line in lines)
                  ManagementText(line, values: values),
              ],
            ),
          ),
          actions: [
            TextButton(
              key: const Key('management-peer-cancel'),
              style: button,
              onPressed: () => Navigator.of(context).pop(false),
              child: const ManagementText('Cancel'),
            ),
            TextButton(
              key: const Key('management-peer-confirm'),
              style: button,
              onPressed: () => Navigator.of(context).pop(true),
              child: ManagementText(action, values: values),
            ),
          ],
        ),
      ),
    ),
  );
  return agreed ?? false;
}

/// After the Host refused an order because someone on [computer] is in charge.
Future<bool> confirmManagementTakenOver(
  BuildContext context,
  ManagementPeerOrder order,
  String computer, {
  bool touch = false,
}) {
  final (consequence, action) = switch (order) {
    ManagementPeerOrder.send => (
      'Its Agent gets your message. {computer} stays in charge.',
      'Send Anyway',
    ),
    ManagementPeerOrder.accept => (
      'The work is accepted and ends there.',
      'Accept Anyway',
    ),
    ManagementPeerOrder.stop => (
      'The Agent working on it there is stopped.',
      'Stop Anyway',
    ),
  };
  return confirmManagementPeerOrder(
    context,
    title: 'Taken Over On Another Computer',
    lines: [
      'This work was taken over on {computer}. Go on anyway?',
      consequence,
    ],
    action: action,
    values: {'computer': computer},
    touch: touch,
  );
}

bool _ended(ManagementAssignmentState state) => switch (state) {
  ManagementAssignmentState.accepted ||
  ManagementAssignmentState.stopped ||
  ManagementAssignmentState.failed ||
  ManagementAssignmentState.lost => true,
  _ => false,
};

/// Who is in charge of work between two computers, in one sentence with its
/// values. Null for the work of one computer and from an older Host.
(String, Map<String, Object?>)? managementPeerOwnerWords(
  ManagementAssignment item,
) {
  final accepted = item.state == ManagementAssignmentState.accepted;
  if (item.remote case final remote?) {
    final values = {'name': remote.hostName};
    if (accepted) {
      return switch (remote.acceptedBy) {
        ManagementPeerOwner.hostUser => ('Accepted on {name}.', values),
        ManagementPeerOwner.hostLead => (
          'Accepted by the lead on {name}.',
          values,
        ),
        ManagementPeerOwner.remoteLead => (
          'Accepted by the lead on this computer.',
          values,
        ),
        ManagementPeerOwner.remoteUser => (
          'Accepted from this computer.',
          values,
        ),
        null => null,
      };
    }
    if (_ended(item.state)) return null;
    return switch (remote.owner) {
      ManagementPeerOwner.hostUser => (
        'Taken over on {name} by its user.',
        values,
      ),
      ManagementPeerOwner.hostLead => (
        'Taken over on {name} by its lead.',
        values,
      ),
      ManagementPeerOwner.remoteLead => (
        'The lead on this computer is in charge.',
        values,
      ),
      ManagementPeerOwner.remoteUser => (
        'You are in charge from this computer.',
        values,
      ),
      null => null,
    };
  }
  final control = item.peerControl;
  if (control == null) return null;
  final values = {'name': item.from ?? ''};
  if (accepted) {
    return switch (control.acceptedBy) {
      ManagementPeerOwner.hostUser => (
        'Accepted on this computer.',
        values,
      ),
      ManagementPeerOwner.hostLead => (
        'Accepted by the lead on this computer.',
        values,
      ),
      ManagementPeerOwner.remoteUser => ('Accepted on {name}.', values),
      ManagementPeerOwner.remoteLead => (
        'Accepted by the lead on {name}.',
        values,
      ),
      null => null,
    };
  }
  if (_ended(item.state)) return null;
  return switch (control.owner) {
    ManagementPeerOwner.hostUser => ('You are in charge of this work.', values),
    ManagementPeerOwner.hostLead => (
      'The lead on this computer is in charge.',
      values,
    ),
    ManagementPeerOwner.remoteUser => ('{name} is in charge.', values),
    ManagementPeerOwner.remoteLead => (
      'The lead on {name} is in charge.',
      values,
    ),
  };
}

/// One line on the newest card of work between two computers.
class ManagementPeerOwnerLine extends StatelessWidget {
  const ManagementPeerOwnerLine(this.item, {super.key, this.phone = false});
  final ManagementAssignment item;

  /// A paired phone, which only stops what a lead gave out.
  final bool phone;

  @override
  Widget build(BuildContext context) {
    final words = managementPeerOwnerWords(item);
    final leadOnly =
        phone && item.remote?.leadBotId != null && !_ended(item.state);
    if (words == null && !leadOnly) return const SizedBox.shrink();
    final theme = Theme.of(context);
    return Text(
      [
        if (words case (final text, final values)?)
          managementText(context, text, values),
        if (leadOnly)
          managementText(
            context,
            'A lead gave this work out, so a phone can only stop it.',
          ),
      ].join(' '),
      key: ValueKey('management-peer-owner-${item.id}'),
      style: theme.textTheme.bodySmall?.copyWith(
        color: theme.colorScheme.onSurfaceVariant,
      ),
    );
  }
}
