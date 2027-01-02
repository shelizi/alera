import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_agent_renewal.dart';
import 'management_colors.dart';
import 'management_link_scope.dart';
import 'management_localizations.dart';
import 'management_main_button.dart';
import 'management_transcript_line.dart';

/// What a person can do with a worker. Anything left out is hidden.
typedef ManagementAssignmentActions = ({
  VoidCallback? open,
  VoidCallback? reply,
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
    'Reported',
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

/// Localized quota-wait label with local `HH:MM` estimate when known.
String managementQuotaWaitText(
  BuildContext context,
  ManagementQuotaPause pause,
) => switch (pause.estimatedTimeText) {
  final time? => managementText(
    context,
    'Waiting for Quota Reset, Est. {time}',
    {'time': time},
  ),
  null => managementText(context, 'Waiting for Quota Reset'),
};

/// What to say about [item], which also depends on who checks its result.
/// That a report waits for others, and until when at the latest.
String managementMergeNote(BuildContext context, DateTime until) =>
    managementText(
      context,
      'Waiting to be merged. The lead gets it by {time} at the latest.',
      {
        'time': MaterialLocalizations.of(context)
            .formatTimeOfDay(TimeOfDay.fromDateTime(until.toLocal())),
      },
    );

String managementWorkLabel(ManagementAssignment item) => switch (item.state) {
  _ when item.quotaPause != null => 'Waiting for Quota Reset',
  // A newer Alera there may know more, and here nobody checks its work.
  ManagementAssignmentState.unknown
      when item.remote != null && item.stateName.isNotEmpty =>
    item.stateName,
  final state when item.remote != null => managementAssignmentLook(state).$1,
  // Nothing starts for a Bot. It ends what it does before.
  ManagementAssignmentState.preparing when item.workerBotId != null =>
    'Waiting for Its Turn',
  ManagementAssignmentState.reported
      when item.leadCheck == ManagementLeadCheck.open =>
    item.continues == null
        ? 'Not Checked Yet'
        : 'New Progress, Not Checked Yet',
  ManagementAssignmentState.reported
      when item.leadCheck == ManagementLeadCheck.checking =>
    'The Lead Is Checking',
  ManagementAssignmentState.reported
      when item.ofUser && item.leadCheck == null =>
    item.continues == null
        ? 'Not Marked as Done'
        : 'New Progress After Acceptance',
  ManagementAssignmentState.reported =>
    item.continues == null
        ? 'Waiting for the Lead to Check'
        : 'New Progress, Waiting for the Lead to Check',
  ManagementAssignmentState.accepted when item.acceptedByBot =>
    'Accepted by the Lead',
  ManagementAssignmentState.accepted
      when item.acceptedEvidence == managementMarkedDone =>
    'Marked as Done',
  final state => managementAssignmentLook(state).$1,
};

/// The color of that. Only what waits for the user or is checked right now
/// stands out.
Color managementWorkTint(ColorScheme colors, ManagementAssignment item) =>
    item.quotaPause != null
    ? ManagementColors.waiting
    : item.state == ManagementAssignmentState.reported &&
          item.leadCheck == ManagementLeadCheck.checking
    ? ManagementColors.working
    : item.state == ManagementAssignmentState.reported && !item.waitsForUser
    ? colors.onSurfaceVariant
    : managementAssignmentTint(colors, item.state);

/// What the lead checked before it accepted [item].
class ManagementWorkEvidence extends StatelessWidget {
  const ManagementWorkEvidence(this.item, {super.key, this.words});
  final ManagementAssignment item;

  /// All of it, where the work only has its beginning.
  final String? words;

  static bool of(ManagementAssignment? item) =>
      item != null &&
      item.state == ManagementAssignmentState.accepted &&
      item.acceptedByBot &&
      (item.acceptedEvidence?.trim().isNotEmpty ?? false);

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(left: 20, top: 4),
    child: Text(
      managementText(context, 'What was checked: {evidence}', {
        'evidence': words ?? item.acceptedEvidence!.trim(),
      }),
      style: Theme.of(context).textTheme.bodySmall
          ?.copyWith(color: ManagementColors.done),
    ),
  );
}

/// One worker, updated in place while it runs.
String? _currentUsageLine(BuildContext context, ManagementCurrentUsage? usage) {
  if (usage == null) return null;
  if (usage.status == 'noData') {
    return managementText(context, 'Usage so far: no data');
  }
  if (usage.status == 'estimated') {
    final pct = usage.weekPercent;
    if (pct != null) {
      final text = pct == pct.roundToDouble()
          ? '${pct.round()}'
          : (pct - double.parse(pct.toStringAsFixed(1))).abs() < 0.005
          ? pct.toStringAsFixed(1)
          : pct.toStringAsFixed(2);
      return managementText(context, 'Usage so far: about {percent}% of week', {
        'percent': text,
      });
    }
    final tokens = usage.tokens;
    if (tokens != null) {
      return managementText(context, 'Usage so far: {tokens} tokens', {
        'tokens': '$tokens',
      });
    }
  }
  return null;
}

class ManagementAssignmentCard extends StatelessWidget {
  const ManagementAssignmentCard({
    super.key,
    required this.item,
    required this.actions,
    required this.expanded,
    required this.onExpanded,
    this.waitingReason,
    this.handNow,
  });

  /// Ends the wait of a report. Null for whoever may only read.
  final VoidCallback? handNow;
  final ManagementAssignment item;
  final ManagementAssignmentActions actions;
  final bool expanded;
  final ValueChanged<bool> onExpanded;

  /// Why the Bot does not know about this yet.
  final String? waitingReason;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: colors.onSurfaceVariant,
    );
    final label = managementWorkLabel(item);
    final icon = managementAssignmentLook(item.state).$2;
    final tint = managementWorkTint(colors, item);
    final place = [
      item.profileName,
      item.workspaceName,
    ].where((part) => part.isNotEmpty).join(' · ');
    final report = item.report?.trim() ?? '';
    final buttons = [('Reply', actions.reply), ('Stop', actions.stop)];
    final touch =
        theme.platform == TargetPlatform.android ||
        theme.platform == TargetPlatform.iOS;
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
            if (item.mergeUntil case final until?)
              managementMergeNote(context, until),
            if (_currentUsageLine(context, item.currentUsage) case final usage?)
              usage,
            if (item.error case final error?) managementText(context, error),
            ...managementRenewalNotes(context, item.renewal),
            if (waitingReason case final reason?)
              managementText(context, 'The Bot was not told yet: {reason}', {
                'reason': managementText(context, reason),
              }),
          ])
            Padding(
              padding: const EdgeInsets.only(left: 20, top: 4),
              child: Text(note, style: muted),
            ),
          if (ManagementWorkEvidence.of(item)) ManagementWorkEvidence(item),
          if (item.mergeUntil != null)
            if (handNow case final now?)
              Align(
                alignment: AlignmentDirectional.centerStart,
                child: Padding(
                  padding: const EdgeInsets.only(left: 12, top: 4),
                  child: TextButton(
                    style: TextButton.styleFrom(
                      visualDensity: VisualDensity.compact,
                      padding: const EdgeInsets.symmetric(horizontal: 8),
                      minimumSize: const Size(0, 28),
                    ),
                    onPressed: ManagementLinkScope.offlineOf(context)
                        ? null
                        : now,
                    child: const ManagementText('Handle Now'),
                  ),
                ),
              ),
          if (actions.open != null ||
              buttons.any((button) => button.$2 != null))
            Padding(
              padding: const EdgeInsets.only(left: 12, top: 4),
              child: Wrap(
                spacing: 4,
                runSpacing: 4,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  if (actions.open case final open?)
                    ManagementOpenAgentButton(touch: touch, onPressed: open),
                  for (final (label, action) in buttons)
                    if (action != null)
                      TextButton(
                        style: TextButton.styleFrom(
                          visualDensity: VisualDensity.compact,
                          padding: const EdgeInsets.symmetric(horizontal: 8),
                          minimumSize: const Size(0, 28),
                        ),
                        // A reply is only written, so it works offline.
                        onPressed:
                            label == 'Stop' &&
                                ManagementLinkScope.offlineOf(context)
                            ? null
                            : action,
                        child: ManagementText(label),
                      ),
                ],
              ),
            ),
        ],
      ),
    );
  }
}
