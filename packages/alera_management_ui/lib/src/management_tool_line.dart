import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'management_localizations.dart';
import 'management_transcript_line.dart';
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
  'read' => Icons.visibility_outlined,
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
  List<ManagementMessage> calls, {
  bool live = false,
}) {
  final counts = <(String, bool), int>{};
  for (final call in calls) {
    if (call.tool == null) continue;
    final kind = switch (call.tool?.toolKind) {
      'read' => 'read',
      'edit' || 'delete' || 'move' => 'edit',
      'search' => 'search',
      'execute' => 'execute',
      'fetch' => 'fetch',
      _ => 'other',
    };
    final going =
        live && const ['pending', 'in_progress'].contains(call.tool!.status);
    counts[(kind, going)] = (counts[(kind, going)] ?? 0) + 1;
  }
  final clauses = [
    for (final MapEntry(key: (kind, going), value: count) in counts.entries)
      managementText(
        context,
        switch ((kind, going, count == 1)) {
          ('read', false, true) => 'Read {count} file',
          ('read', false, _) => 'Read {count} files',
          ('read', true, true) => 'Reading {count} file',
          ('read', true, _) => 'Reading {count} files',
          ('edit', false, true) => 'Edited {count} file',
          ('edit', false, _) => 'Edited {count} files',
          ('edit', true, true) => 'Editing {count} file',
          ('edit', true, _) => 'Editing {count} files',
          ('search', false, true) => 'Searched {count} time',
          ('search', false, _) => 'Searched {count} times',
          ('search', true, true) => 'Searching {count} time',
          ('search', true, _) => 'Searching {count} times',
          ('execute', false, true) => 'Ran {count} command',
          ('execute', false, _) => 'Ran {count} commands',
          ('execute', true, true) => 'Running {count} command',
          ('execute', true, _) => 'Running {count} commands',
          ('fetch', false, true) => 'Opened {count} web page',
          ('fetch', false, _) => 'Opened {count} web pages',
          ('fetch', true, true) => 'Opening {count} web page',
          ('fetch', true, _) => 'Opening {count} web pages',
          (_, false, true) => 'Used {count} tool',
          (_, false, _) => 'Used {count} tools',
          (_, true, true) => 'Using {count} tool',
          _ => 'Using {count} tools',
        },
        {'count': count},
      ),
  ];
  if (managementLocaleIndex(managementLocale(context)) != null) {
    return clauses.join('、');
  }
  final said = [
    for (final (index, clause) in clauses.indexed)
      index == 0 ? clause : '${clause[0].toLowerCase()}${clause.substring(1)}',
  ];
  return switch (said) {
    [] => '',
    [final only] => only,
    [final first, final second] => '$first and $second',
    [...final head, final last] => '${head.join(', ')}, and $last',
  };
}

String? managementToolProblems(
  BuildContext context,
  List<ManagementMessage> calls,
) {
  final failed = calls.where((call) => call.tool?.status == 'failed').length;
  return failed == 0
      ? null
      : '· ${managementText(context, '{count} failed', {'count': failed})}';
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
    this.live = false,
  });
  final List<ManagementMessage> calls;

  /// The turn goes on and nothing but these calls came last.
  final bool live;
  final bool touch;
  final bool open;
  final VoidCallback onTap;
  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    final kinds = {for (final call in calls) ?call.tool?.toolKind};
    final going =
        live &&
        calls.any(
          (call) =>
              const ['pending', 'in_progress'].contains(call.tool?.status),
        );
    final trailing = [
      ?managementToolProblems(context, calls),
      if (going) calls.lastWhere((call) => call.tool != null).text,
    ].join(' ');
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ManagementTranscriptLine(
          label: managementToolSentence(context, calls, live: live),
          icon: _toolIcon(kinds.length == 1 ? kinds.single : null),
          touch: touch,
          trailing: trailing.isEmpty ? null : trailing,
          pulsing: going,
          badge: managementChangeBadge(calls),
          open: open,
          onTap: onTap,
        ),
        if (open)
          Container(
            margin: const EdgeInsets.only(left: 7),
            padding: const EdgeInsets.only(left: 13),
            decoration: BoxDecoration(
              border: Border(
                left: BorderSide(
                  color: Theme.of(context).colorScheme.outlineVariant,
                ),
              ),
            ),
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
    this.live = false,
  });
  final ManagementMessage message;
  final bool touch;
  final bool open;
  final VoidCallback onTap;

  /// The turn is running, so an unfinished call is too.
  final bool live;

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
          pulsing: live && tool.status == 'in_progress',
          badge: managementChangeBadge([message]),
          trailing:
              tool.status == 'completed' ||
                  tool.status == null ||
                  live && tool.status == 'in_progress'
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
