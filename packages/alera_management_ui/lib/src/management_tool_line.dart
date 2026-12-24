import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'management_localizations.dart';
import 'management_message_rows.dart';
import 'management_tool_detail_view.dart';

String managementToolStatusLabel(String? status) => switch (status) {
  'pending' => 'Queued',
  'in_progress' => 'Running',
  'completed' => 'Completed',
  'failed' => 'Failed',
  'cancelled' => 'Cancelled',
  null => 'Status not reported',
  _ => status,
};

IconData _toolIcon(String? kind) => switch (kind) {
  'read' => Icons.description_outlined,
  'edit' || 'delete' || 'move' => Icons.edit_outlined,
  'search' => Icons.search,
  'execute' => Icons.terminal,
  'fetch' => Icons.public,
  _ => Icons.build_outlined,
};

/// Says what a run of calls did, by kind, in the order the kinds first came.
/// Calls whose kind the Agent did not report count as plain tools.
String managementToolSentence(
  BuildContext context,
  List<ManagementMessage> calls,
) {
  final counts = <String, int>{};
  for (final call in calls) {
    final kind = switch (call.tool?.toolKind) {
      'read' => 'read',
      'edit' || 'delete' || 'move' => 'edit',
      'search' => 'search',
      'execute' => 'execute',
      'fetch' => 'fetch',
      _ => 'other',
    };
    counts[kind] = (counts[kind] ?? 0) + 1;
  }
  final clauses = [
    for (final MapEntry(key: kind, value: count) in counts.entries)
      managementText(
        context,
        switch ((kind, count == 1)) {
          ('read', true) => 'Read {count} file',
          ('read', _) => 'Read {count} files',
          ('edit', true) => 'Changed {count} file',
          ('edit', _) => 'Changed {count} files',
          ('search', true) => 'Searched {count} time',
          ('search', _) => 'Searched {count} times',
          ('execute', true) => 'Ran {count} command',
          ('execute', _) => 'Ran {count} commands',
          ('fetch', true) => 'Opened {count} web page',
          ('fetch', _) => 'Opened {count} web pages',
          (_, true) => 'Used {count} tool',
          _ => 'Used {count} tools',
        },
        {'count': count},
      ),
  ];
  if (managementLocaleIndex(managementLocale(context)) != null) {
    return clauses.join('、');
  }
  return [
    for (final (index, clause) in clauses.indexed)
      index == 0 ? clause : '${clause[0].toLowerCase()}${clause.substring(1)}',
  ].join(', ');
}

String? managementToolProblems(
  BuildContext context,
  List<ManagementMessage> calls,
) {
  final failed = calls.where((call) => call.tool?.status == 'failed').length;
  return failed == 0
      ? null
      : managementText(context, '{count} failed', {'count': failed});
}

/// Changed lines of all these calls, or null when nothing was changed.
Widget? managementChangeBadge(Iterable<ManagementMessage> calls) {
  final files = [for (final call in calls) ...?call.tool?.files];
  return files.isEmpty ? null : ManagementLineCounts(files: files);
}

/// Several calls behind one sentence.
class ManagementToolRunLine extends StatelessWidget {
  const ManagementToolRunLine({
    super.key,
    required this.calls,
    required this.touch,
    required this.open,
    required this.onTap,
    required this.children,
  });
  final List<ManagementMessage> calls;
  final bool touch;
  final bool open;
  final VoidCallback onTap;
  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    final problems = managementToolProblems(context, calls);
    final kinds = calls.map((call) => call.tool?.toolKind).toSet();
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ManagementTranscriptLine(
          label: managementToolSentence(context, calls),
          icon: _toolIcon(kinds.length == 1 ? kinds.single : null),
          touch: touch,
          trailing: problems,
          failed: problems != null,
          badge: managementChangeBadge(calls),
          open: open,
          onTap: onTap,
        ),
        if (open)
          Padding(
            padding: const EdgeInsets.only(left: 21),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: children,
            ),
          ),
      ],
    );
  }
}

/// One call. Its input and output are loaded when it is opened.
class ManagementToolLine extends StatelessWidget {
  const ManagementToolLine({
    super.key,
    required this.message,
    required this.touch,
    required this.open,
    required this.onTap,
    this.details,
  });
  final ManagementMessage message;
  final bool touch;
  final bool open;
  final VoidCallback onTap;

  /// Builds what was saved about the call, or its summary without that.
  final Widget Function(Widget summary)? details;

  @override
  Widget build(BuildContext context) {
    final tool = message.tool!;
    final failed = tool.status == 'failed';
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ManagementTranscriptLine(
          label: message.text,
          icon: _toolIcon(tool.toolKind),
          touch: touch,
          failed: failed,
          badge: managementChangeBadge([message]),
          trailing: tool.status == 'completed' || tool.status == null
              ? null
              : managementText(context, managementToolStatusLabel(tool.status)),
          open: open,
          onTap: onTap,
        ),
        if (open)
          Padding(
            padding: const EdgeInsets.only(left: 21, bottom: 8),
            child: switch (details) {
              final details? => details(_summary(context, tool)),
              null => _summary(context, tool),
            },
          ),
      ],
    );
  }

  Widget _summary(BuildContext context, ManagementToolCall tool) {
    final theme = Theme.of(context);
    final small = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    return DefaultTextStyle.merge(
      style: small,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          SelectableText(message.text, style: small),
          const SizedBox(height: 4),
          Text(
            managementText(
              context,
              tool.updates == 1
                  ? '{status} · {count} event'
                  : '{status} · {count} events',
              {
                'status': managementText(
                  context,
                  managementToolStatusLabel(tool.status),
                ),
                'count': tool.updates,
              },
            ),
          ),
          const SizedBox(height: 4),
          const ManagementText('Reported status history'),
          for (final state in tool.statuses)
            Text(
              '• ${managementText(context, managementToolStatusLabel(state))}',
            ),
          if (tool.statuses.isEmpty)
            const ManagementText('No status reported by the Agent.'),
          if (tool.toolKind != null)
            ManagementText(
              'Tool type: {kind}',
              values: {'kind': managementText(context, tool.toolKind!)},
            ),
          if (tool.resultSummary case final summary?) ...[
            const SizedBox(height: 4),
            const ManagementText('Latest reported result'),
            if (summary.values.every((n) => n == 0))
              const ManagementText('No result items reported in this update.')
            else
              Wrap(
                spacing: 8,
                children: [
                  for (final entry in summary.entries)
                    if (entry.value > 0)
                      Text(
                        '${managementText(context, entry.key)}: ${entry.value}',
                      ),
                ],
              ),
          ],
          if (tool.id != null)
            Row(
              children: [
                Flexible(child: SelectableText(tool.id!, style: small)),
                IconButton(
                  tooltip: managementText(context, 'Copy tool call ID'),
                  icon: const Icon(Icons.copy_outlined, size: 14),
                  onPressed: () => unawaited(
                    Clipboard.setData(ClipboardData(text: tool.id!)),
                  ),
                ),
              ],
            ),
          const ManagementText('No input or output was saved for this call.'),
        ],
      ),
    );
  }
}
