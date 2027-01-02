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

class ManagementDispatchOrderEditor extends StatelessWidget {
  const ManagementDispatchOrderEditor({
    super.key,
    this.lead = false,
    required this.rows,
    required this.enabled,
    required this.onAdd,
    required this.onMoveUp,
    required this.onMoveDown,
    required this.onRemove,
    required this.onAgentChanged,
    required this.loadModels,
  });

  final bool lead;
  final List<ManagementDispatchOrderRowDraft> rows;
  final bool enabled;
  final VoidCallback onAdd;
  final ValueChanged<int> onMoveUp;
  final ValueChanged<int> onMoveDown;
  final ValueChanged<int> onRemove;
  final void Function(int index, String agent) onAgentChanged;
  final Future<ManagementAgentModels> Function(String agent) loadModels;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final prefix = lead ? 'management-lead-order' : 'management-dispatch-order';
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
        ManagementText(
          lead
              ? 'When quota runs out, switch to the next available lead Agent. Leave empty to disable automatic switching.'
              : 'When no Agent is named, Alera picks the first available Agent in this order, skipping Agents that are not installed, waiting for confirmation, or known to be out of quota. Leave empty to keep the current behavior.',
          style: theme.textTheme.bodySmall?.copyWith(
            color: theme.colorScheme.onSurfaceVariant,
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
        for (var i = 0; i < rows.length; i++)
          ManagementDispatchOrderRow(
            key: ObjectKey(rows[i]),
            lead: lead,
            index: i,
            count: rows.length,
            draft: rows[i],
            enabled: enabled,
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
    required this.changed,
    required this.invalid,
    required this.onOpen,
  });

  final bool lead;

  /// The names of the Agents, in the order.
  final List<String> agents;
  final bool changed;
  final bool invalid;
  final VoidCallback onOpen;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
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
            ManagementText('Not Set', style: muted)
          else
            Text(
              agents.join(' › '),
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
