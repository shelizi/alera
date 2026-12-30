import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_localizations.dart';

const int maxManagementDispatchOrderEntries = 20;

/// Mirrors the canonical agent ids and display names from `AGENT_DESCRIPTORS`.
const List<({String id, String name})> managementDispatchOrderAgents = [
  (id: 'codex', name: 'Codex'),
  (id: 'claude', name: 'Claude Code'),
  (id: 'copilot', name: 'GitHub Copilot'),
  (id: 'cursor', name: 'Cursor'),
  (id: 'agy', name: 'Antigravity'),
  (id: 'opencode', name: 'OpenCode'),
  (id: 'opencode2', name: 'OpenCode 2'),
  (id: 'pi', name: 'Pi'),
  (id: 'amp', name: 'Amp'),
  (id: 'grok', name: 'Grok Build'),
  (id: 'devin', name: 'Devin'),
  (id: 'fx', name: 'fx'),
  (id: 'vibe', name: 'Mistral Vibe'),
];

final managementLeadAgents = managementDispatchOrderAgents.where(
  (agent) => const {
    'codex',
    'claude',
    'agy',
    'devin',
    'pi',
    'grok',
    'vibe',
  }.contains(agent.id),
);

class ManagementDispatchOrderRowDraft {
  ManagementDispatchOrderRowDraft({
    required this.agent,
    String? model,
    String? effort,
  }) : model = TextEditingController(text: model ?? ''),
       effort = TextEditingController(text: effort ?? '');

  String agent;
  final TextEditingController model;
  final TextEditingController effort;

  ManagementDispatchOrderEntry toEntry() {
    final trimmedModel = model.text.trim();
    final trimmedEffort = effort.text.trim();
    return ManagementDispatchOrderEntry(
      agent: agent,
      model: trimmedModel.isEmpty ? null : trimmedModel,
      effort: trimmedEffort.isEmpty ? null : trimmedEffort,
    );
  }

  void dispose() {
    model.dispose();
    effort.dispose();
  }
}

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
  });

  final bool lead;
  final List<ManagementDispatchOrderRowDraft> rows;
  final bool enabled;
  final VoidCallback onAdd;
  final ValueChanged<int> onMoveUp;
  final ValueChanged<int> onMoveDown;
  final ValueChanged<int> onRemove;
  final void Function(int index, String agent) onAgentChanged;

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
          _DispatchOrderRow(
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
          ),
      ],
    );
  }
}

class _DispatchOrderRow extends StatelessWidget {
  const _DispatchOrderRow({
    super.key,
    required this.lead,
    required this.index,
    required this.count,
    required this.draft,
    required this.enabled,
    required this.onMoveUp,
    required this.onMoveDown,
    required this.onRemove,
    required this.onAgentChanged,
  });

  final bool lead;
  final int index;
  final int count;
  final ManagementDispatchOrderRowDraft draft;
  final bool enabled;
  final VoidCallback onMoveUp;
  final VoidCallback onMoveDown;
  final VoidCallback onRemove;
  final ValueChanged<String> onAgentChanged;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final prefix = lead ? 'management-lead-order' : 'management-dispatch-order';
    final agents = lead ? managementLeadAgents : managementDispatchOrderAgents;
    final known = agents.any((item) => item.id == draft.agent);
    return Container(
      key: Key('$prefix-row-$index'),
      padding: const EdgeInsets.all(8),
      decoration: BoxDecoration(
        border: Border.all(color: theme.colorScheme.outlineVariant),
        borderRadius: BorderRadius.circular(8),
      ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: 8,
        children: [
          Row(
            spacing: 4,
            children: [
              Text('${index + 1}.', style: theme.textTheme.labelMedium),
              Expanded(
                child: DropdownButtonFormField<String>(
                  key: Key('$prefix-agent-$index'),
                  initialValue: draft.agent,
                  isExpanded: true,
                  decoration: InputDecoration(
                    labelText: managementText(context, 'Agent'),
                    isDense: true,
                  ),
                  items: [
                    for (final item in agents)
                      DropdownMenuItem(value: item.id, child: Text(item.name)),
                    if (!known)
                      DropdownMenuItem(
                        value: draft.agent,
                        child: Text(draft.agent),
                      ),
                  ],
                  onChanged: enabled
                      ? (value) {
                          if (value != null) onAgentChanged(value);
                        }
                      : null,
                ),
              ),
              IconButton(
                key: Key('$prefix-up-$index'),
                tooltip: managementText(context, 'Move Up'),
                onPressed: enabled && index > 0 ? onMoveUp : null,
                icon: const Icon(Icons.arrow_upward, size: 18),
              ),
              IconButton(
                key: Key('$prefix-down-$index'),
                tooltip: managementText(context, 'Move Down'),
                onPressed: enabled && index + 1 < count ? onMoveDown : null,
                icon: const Icon(Icons.arrow_downward, size: 18),
              ),
              IconButton(
                key: Key('$prefix-remove-$index'),
                tooltip: managementText(context, 'Remove'),
                onPressed: enabled ? onRemove : null,
                icon: const Icon(Icons.delete_outline, size: 18),
              ),
            ],
          ),
          Row(
            spacing: 8,
            children: [
              Expanded(
                child: TextField(
                  key: Key('$prefix-model-$index'),
                  controller: draft.model,
                  enabled: enabled,
                  decoration: InputDecoration(
                    labelText: managementText(context, 'Model (Optional)'),
                    isDense: true,
                  ),
                ),
              ),
              Expanded(
                child: TextField(
                  key: Key('$prefix-effort-$index'),
                  controller: draft.effort,
                  enabled: enabled,
                  decoration: InputDecoration(
                    labelText: managementText(context, 'Effort (Optional)'),
                    isDense: true,
                  ),
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }
}
