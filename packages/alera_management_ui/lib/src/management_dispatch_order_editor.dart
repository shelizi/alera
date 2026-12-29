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
    required this.rows,
    required this.enabled,
    required this.onAdd,
    required this.onMoveUp,
    required this.onMoveDown,
    required this.onRemove,
    required this.onAgentChanged,
  });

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
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: 8,
      children: [
        Row(
          children: [
            Expanded(
              child: ManagementText(
                'Dispatch Order',
                style: theme.textTheme.titleSmall,
              ),
            ),
            TextButton.icon(
              key: const Key('management-dispatch-order-add'),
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
          'When no Agent is named, Alera picks the first available Agent in this order, skipping Agents that are not installed, waiting for confirmation, or known to be out of quota. Leave empty to keep the current behavior.',
          style: theme.textTheme.bodySmall?.copyWith(
            color: theme.colorScheme.onSurfaceVariant,
          ),
        ),
        if (rows.isEmpty)
          ManagementText(
            'No dispatch order configured. The lead picks an Agent as before.',
            key: const Key('management-dispatch-order-empty'),
            style: theme.textTheme.bodySmall?.copyWith(
              color: theme.colorScheme.onSurfaceVariant,
            ),
          ),
        for (var i = 0; i < rows.length; i++)
          _DispatchOrderRow(
            key: ObjectKey(rows[i]),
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
    required this.index,
    required this.count,
    required this.draft,
    required this.enabled,
    required this.onMoveUp,
    required this.onMoveDown,
    required this.onRemove,
    required this.onAgentChanged,
  });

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
    final known = managementDispatchOrderAgents.any(
      (item) => item.id == draft.agent,
    );
    return Container(
      key: Key('management-dispatch-order-row-$index'),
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
                  key: Key('management-dispatch-order-agent-$index'),
                  initialValue: draft.agent,
                  isExpanded: true,
                  decoration: InputDecoration(
                    labelText: managementText(context, 'Agent'),
                    isDense: true,
                  ),
                  items: [
                    for (final item in managementDispatchOrderAgents)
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
                key: Key('management-dispatch-order-up-$index'),
                tooltip: managementText(context, 'Move Up'),
                onPressed: enabled && index > 0 ? onMoveUp : null,
                icon: const Icon(Icons.arrow_upward, size: 18),
              ),
              IconButton(
                key: Key('management-dispatch-order-down-$index'),
                tooltip: managementText(context, 'Move Down'),
                onPressed: enabled && index + 1 < count ? onMoveDown : null,
                icon: const Icon(Icons.arrow_downward, size: 18),
              ),
              IconButton(
                key: Key('management-dispatch-order-remove-$index'),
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
                  key: Key('management-dispatch-order-model-$index'),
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
                  key: Key('management-dispatch-order-effort-$index'),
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
