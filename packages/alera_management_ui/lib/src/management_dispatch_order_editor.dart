import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_dispatch_order_row.dart';
import 'management_localizations.dart';

export 'management_dispatch_order_row.dart'
    show
        managementDispatchAgentName,
        maxManagementDispatchOrderEntries,
        managementDispatchOrderAgents,
        managementLeadAgents,
        ManagementDispatchOrderRowDraft;

bool sameDispatchOrder(
  List<ManagementDispatchOrderEntry> a,
  List<ManagementDispatchOrderEntry> b,
) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

bool validLocalDispatchOrder(List<ManagementDispatchOrderEntry> entries) {
  if (entries.length > maxManagementDispatchOrderEntries) return false;
  final seen = <(String, String?, String?)>{};
  for (final entry in entries) {
    if (!seen.add((entry.agent, entry.model, entry.effort))) return false;
  }
  return true;
}

String managementDispatchReasonText(
  BuildContext context,
  ManagementDispatchOrderPreview item,
) {
  final percent = item.percent;
  final hours = item.resetsInHours;
  return switch (item.reasonKind) {
    'behindSoonReset' when percent != null && hours != null => managementText(
      context,
      '{percent}% behind, resets in {hours}h',
      values: {'percent': percent, 'hours': hours},
    ),
    'behindSoonReset' when hours != null => managementText(
      context,
      'Behind daily target, resets in {hours}h',
      values: {'hours': hours},
    ),
    'overDailyTarget' when percent != null => managementText(
      context,
      '{percent}% over today target',
      values: {'percent': percent},
    ),
    'ahead' when percent != null => managementText(
      context,
      '{percent}% ahead',
      values: {'percent': percent},
    ),
    'behind' when percent != null => managementText(
      context,
      '{percent}% behind',
      values: {'percent': percent},
    ),
    'exhausted' => managementText(context, 'Quota exhausted'),
    'onPace' => managementText(context, 'On pace'),
    _ => managementText(context, 'Following list order'),
  };
}

class ManagementDispatchOrderEditor extends StatelessWidget {
  const ManagementDispatchOrderEditor({
    super.key,
    this.lead = false,
    required this.rows,
    required this.enabled,
    this.mode,
    this.savedMode,
    this.onModeChanged,
    this.preview = const [],
    required this.onAdd,
    required this.onMoveUp,
    required this.onMoveDown,
    this.onReorder,
    required this.onRemove,
    required this.onAgentChanged,
    required this.loadModels,
  });

  final bool lead;
  final List<ManagementDispatchOrderRowDraft> rows;
  final bool enabled;
  final String? mode;
  final String? savedMode;
  final ValueChanged<String>? onModeChanged;
  final List<ManagementDispatchOrderPreview> preview;
  final VoidCallback onAdd;
  final ValueChanged<int> onMoveUp;
  final ValueChanged<int> onMoveDown;
  final void Function(int oldIndex, int newIndex)? onReorder;
  final ValueChanged<int> onRemove;
  final void Function(int index, String agent) onAgentChanged;
  final Future<ManagementAgentModels> Function(String agent) loadModels;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final prefix = lead ? 'management-lead-order' : 'management-dispatch-order';
    final isAuto = !lead && mode == 'auto';
    final isManual = !lead && mode == 'manual';
    final showOrderButtons = lead || !isAuto;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: 8,
      children: [
        Row(
          children: [
            Expanded(
              child: ManagementText(
                lead ? 'Lead Agent Order' : 'Dispatch Order',
                style: theme.textTheme.titleSmall,
              ),
            ),
            TextButton.icon(
              key: Key('$prefix-add'),
              onPressed:
                  enabled && rows.length < maxManagementDispatchOrderEntries
                  ? onAdd
                  : null,
              icon: const Icon(Icons.add, size: 16),
              label: const ManagementText('Add Agent'),
            ),
          ],
        ),
        if (!lead && mode != null && onModeChanged != null) ...[
          SegmentedButton<String>(
            key: const Key('management-dispatch-order-mode'),
            segments: [
              ButtonSegment(value: 'auto', label: const ManagementText('Auto')),
              ButtonSegment(
                value: 'manual',
                label: const ManagementText('Manual Order'),
              ),
            ],
            selected: {mode!},
            onSelectionChanged: enabled
                ? (selection) => onModeChanged!(selection.first)
                : null,
          ),
          ManagementText(
            isAuto
                ? 'Orders eligible Agents by quota pace: behind and resetting soon first, ahead last, falling back to your list order when pace is even or unknown.'
                : 'Strictly follows your list order, skipping only Agents that are exhausted or unavailable; quota status is still shown without changing order.',
            style: theme.textTheme.bodySmall?.copyWith(
              color: theme.colorScheme.onSurfaceVariant,
            ),
          ),
        ] else
          ManagementText(
            lead
                ? 'When quota runs out, switch to the next available lead Agent. Leave empty to disable automatic switching.'
                : 'When no Agent is named, Alera picks the first available Agent in this order, skipping Agents that are not installed, waiting for confirmation, or known to be out of quota. Leave empty to keep the current behavior.',
            style: theme.textTheme.bodySmall?.copyWith(
              color: theme.colorScheme.onSurfaceVariant,
            ),
          ),
        if (isAuto && mode == savedMode && preview.isNotEmpty)
          Container(
            key: const Key('management-dispatch-order-preview'),
            padding: const EdgeInsets.all(10),
            decoration: BoxDecoration(
              color: theme.colorScheme.surfaceContainerHighest.withValues(
                alpha: 0.45,
              ),
              borderRadius: BorderRadius.circular(8),
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              spacing: 4,
              children: [
                ManagementText(
                  'Saved Quota Ranking',
                  style: theme.textTheme.labelMedium,
                ),
                for (final item in preview)
                  Text(
                    '${item.rank}. ${managementDispatchAgentName(context, item.agent)} - ${managementDispatchReasonText(context, item)}',
                    style: theme.textTheme.bodySmall?.copyWith(
                      color: theme.colorScheme.onSurfaceVariant,
                    ),
                  ),
              ],
            ),
          ),
        if (rows.isEmpty)
          ManagementText(
            lead ? 'Automatic switching is off.' : 'No dispatch order configured. The lead picks an Agent as before.',
            key: Key('$prefix-empty'),
            style: theme.textTheme.bodySmall?.copyWith(
              color: theme.colorScheme.onSurfaceVariant,
            ),
          ),
        if (isManual && onReorder != null && rows.isNotEmpty)
          ReorderableListView.builder(
            key: const Key('management-dispatch-order-reorder-list'),
            shrinkWrap: true,
            physics: const NeverScrollableScrollPhysics(),
            buildDefaultDragHandles: false,
            itemCount: rows.length,
            onReorder: (oldIndex, newIndex) {
              if (!enabled) return;
              final target = newIndex > oldIndex ? newIndex - 1 : newIndex;
              if (target != oldIndex) onReorder!(oldIndex, target);
            },
            itemBuilder: (context, i) => Padding(
              key: ObjectKey(rows[i]),
              padding: const EdgeInsets.only(bottom: 8),
              child: ManagementDispatchOrderRow(
                lead: false,
                index: i,
                count: rows.length,
                draft: rows[i],
                enabled: enabled,
                showOrderButtons: true,
                dragHandle: ReorderableDragStartListener(
                  index: i,
                  enabled: enabled,
                  child: const Padding(
                    padding: EdgeInsets.symmetric(horizontal: 2),
                    child: Icon(Icons.drag_handle, size: 18),
                  ),
                ),
                onMoveUp: () => onMoveUp(i),
                onMoveDown: () => onMoveDown(i),
                onRemove: () => onRemove(i),
                onAgentChanged: (agent) => onAgentChanged(i, agent),
                loadModels: loadModels,
              ),
            ),
          )
        else
          for (var i = 0; i < rows.length; i++)
            ManagementDispatchOrderRow(
              key: ObjectKey(rows[i]),
              lead: lead,
              index: i,
              count: rows.length,
              draft: rows[i],
              enabled: enabled,
              showOrderButtons: showOrderButtons,
              onMoveUp: () => onMoveUp(i),
              onMoveDown: () => onMoveDown(i),
              onRemove: () => onRemove(i),
              onAgentChanged: (agent) => onAgentChanged(i, agent),
              loadModels: loadModels,
            ),
      ],
    );
  }
}

/// One line in the settings for one of the orders, which is edited on a page of
/// its own. What needs attention shows here while the page is closed.
class ManagementDispatchOrderSummary extends StatelessWidget {
  const ManagementDispatchOrderSummary({
    super.key,
    required this.lead,
    required this.agents,
    this.mode,
    required this.changed,
    required this.invalid,
    required this.onOpen,
  });

  final bool lead;

  /// The names of the Agents, in the order.
  final List<String> agents;

  /// `'auto'` or `'manual'` for worker dispatch order; null for lead order.
  final String? mode;
  final bool changed;
  final bool invalid;
  final VoidCallback onOpen;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    final modeLabel = switch (mode) {
      'auto' => managementText(context, 'Auto'),
      'manual' => managementText(context, 'Manual Order'),
      _ => null,
    };
    final agentsText = agents.join(' › ');
    return ListTile(
      key: Key(
        lead ? 'management-lead-order-open' : 'management-dispatch-order-open',
      ),
      contentPadding: EdgeInsets.zero,
      title: ManagementText(lead ? 'Lead Agent Order' : 'Dispatch Order'),
      subtitle: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (agents.isEmpty)
            ManagementText(
              modeLabel == null ? 'Not Set' : '$modeLabel',
              style: muted,
            )
          else
            Text(
              modeLabel == null ? agentsText : '$modeLabel · $agentsText',
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: muted,
            ),
          if (invalid)
            ManagementText(
              'Duplicate entries or invalid model/effort values cannot be saved.',
              style: muted?.copyWith(color: theme.colorScheme.error),
            )
          else if (changed)
            ManagementText(
              'Not saved yet.',
              style: muted?.copyWith(color: theme.colorScheme.primary),
            ),
        ],
      ),
      trailing: const Icon(Icons.chevron_right, size: 20),
      onTap: onOpen,
    );
  }
}
