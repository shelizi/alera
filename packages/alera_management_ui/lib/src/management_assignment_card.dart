import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_colors.dart';
import 'management_localizations.dart';
import 'management_main_button.dart';
import 'management_transcript_line.dart';

/// What a person can do with a worker. Anything left out is hidden.
typedef ManagementAssignmentActions = ({
  VoidCallback? open,
  VoidCallback? reply,
  VoidCallback? accept,
  VoidCallback? stop,
});

(String, IconData) managementAssignmentLook(
  ManagementAssignmentState state,
) => switch (state) {
  ManagementAssignmentState.preparing => ('Starting', Icons.hourglass_empty),
  ManagementAssignmentState.running => ('Working', Icons.autorenew),
  ManagementAssignmentState.needsInput => (
    'Needs an Answer',
    Icons.help_outline,
  ),
  ManagementAssignmentState.reported => (
    'Reported, Not Checked',
    Icons.mark_chat_unread_outlined,
  ),
  ManagementAssignmentState.accepted => (
    'Accepted',
    Icons.check_circle_outline,
  ),
  ManagementAssignmentState.failed => ('Did Not Start', Icons.error_outline),
  ManagementAssignmentState.stopped => ('Stopped', Icons.stop_circle_outlined),
  ManagementAssignmentState.lost => ('Terminal Closed', Icons.link_off),
  ManagementAssignmentState.uncertain ||
  ManagementAssignmentState.unknown => ('State Unknown', Icons.warning_amber),
};

/// One worker, updated in place while it runs.
class ManagementAssignmentCard extends StatelessWidget {
  const ManagementAssignmentCard({
    super.key,
    required this.item,
    required this.actions,
    required this.expanded,
    required this.onExpanded,
    this.waitingReason,
    this.touch = false,
    this.accepting = false,
    this.notAccepted,
  });
  final ManagementAssignment item;
  final ManagementAssignmentActions actions;
  final bool expanded;
  final ValueChanged<bool> onExpanded;

  /// Why the Bot does not know about this yet.
  final String? waitingReason;
  final bool touch;
  final bool accepting;

  /// Why the result could not be accepted.
  final String? notAccepted;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: colors.onSurfaceVariant,
    );
    final (label, icon) = managementAssignmentLook(item.state);
    final tint = managementAssignmentTint(colors, item.state);
    final place = [
      item.profileName,
      item.workspaceName,
    ].where((part) => part.isNotEmpty).join(' · ');
    final report = item.report?.trim() ?? '';
    final buttons = [
      ('Open Agent', actions.open),
      ('Reply', actions.reply),
      ('Stop', actions.stop),
    ];
    return Container(
      padding: const EdgeInsets.all(8),
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(10),
        border: Border.all(color: colors.outlineVariant),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              Icon(icon, size: 14, color: tint),
              const SizedBox(width: 6),
              Expanded(
                child: Text(
                  item.title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: managementBody(context),
                ),
              ),
              const SizedBox(width: 8),
              ManagementText(label, style: muted?.copyWith(color: tint)),
            ],
          ),
          if (place.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(left: 20),
              child: Text(
                place,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: muted,
              ),
            ),
          if (report.isNotEmpty) ...[
            const SizedBox(height: 6),
            Semantics(
              button: true,
              expanded: expanded,
              child: InkWell(
                onTap: () => onExpanded(!expanded),
                borderRadius: BorderRadius.circular(6),
                child: Padding(
                  padding: const EdgeInsets.only(left: 20),
                  child: Text(
                    item.reportTruncated && expanded ? '$report…' : report,
                    maxLines: expanded ? null : 3,
                    overflow: expanded ? null : TextOverflow.ellipsis,
                    style: theme.textTheme.bodySmall,
                  ),
                ),
              ),
            ),
          ],
          for (final note in [
            if (item.error case final error?) managementText(context, error),
            if (waitingReason case final reason?)
              managementText(context, 'The Bot was not told yet: {reason}', {
                'reason': managementText(context, reason),
              }),
          ])
            Padding(
              padding: const EdgeInsets.only(left: 20, top: 4),
              child: Text(note, style: muted),
            ),
          if (actions.accept != null ||
              buttons.any((button) => button.$2 != null))
            Padding(
              padding: EdgeInsets.only(
                left: actions.accept == null ? 12 : 20,
                top: actions.accept == null ? 4 : 8,
              ),
              child: Wrap(
                spacing: 4,
                runSpacing: 4,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  if (actions.accept case final accept?)
                    ManagementMainButton.accept(
                      onPressed: accepting ? null : accept,
                      touch: touch,
                      busy: accepting,
                    ),
                  for (final (label, action) in buttons)
                    if (action != null)
                      TextButton(
                        style: TextButton.styleFrom(
                          visualDensity: VisualDensity.compact,
                          padding: const EdgeInsets.symmetric(horizontal: 8),
                          minimumSize: const Size(0, 28),
                        ),
                        onPressed: action,
                        child: ManagementText(label),
                      ),
                ],
              ),
            ),
          if (notAccepted case final problem?)
            Padding(
              padding: const EdgeInsets.only(left: 20, top: 4),
              child: ManagementNotAccepted(problem),
            ),
        ],
      ),
    );
  }
}
