import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_assignment_card.dart';
import 'management_changed_files.dart';
import 'management_chat_cards.dart';
import 'management_close_question.dart';
import 'management_localizations.dart';
import 'management_message_rows.dart';
import 'management_reminder_lines.dart';
import 'management_room_origin.dart';
import 'management_tool_detail_view.dart';
import 'management_tool_line.dart';
import 'management_transcript_line.dart';
import 'management_transcript_rows.dart';

String managementStatusText(BuildContext context, String source) {
  const prefixes = {
    'Turn: ': 'Turn: {reason}',
    'Management action: ': 'Management action: {status}',
  };
  for (final entry in prefixes.entries) {
    if (source.startsWith(entry.key)) {
      final value = managementText(context, source.substring(entry.key.length));
      return managementText(context, entry.value, {
        'reason': value,
        'status': value,
      });
    }
  }
  return managementText(context, source);
}

String managementReceiptText(BuildContext context, ManagementJson receipt) => [
  receipt['updatedAt'],
  receipt['actionId'],
  receipt['note'],
  switch (receipt['taskStatus']) {
    'startObserved' => managementText(
      context,
      'Matching native turn started; end not confirmed.',
    ),
    'turnEnded' => managementText(
      context,
      'Matching native turn ended; work success is not verified.',
    ),
    'interrupted' => managementText(
      context,
      'Matching native turn was interrupted.',
    ),
    'notObserved' => managementText(context, 'Agent turn not verified.'),
    _ => null,
  },
  if (receipt['reportAvailable'] == true)
    managementText(
      context,
      'A bounded Agent report is available to the management conversation.',
    ),
].whereType<String>().join('\n');

void _remember(Set<String> open, String key) {
  if (open.length >= 256) open.remove(open.first);
  open.add(key);
}

Widget buildManagementToolCard({
  required String sessionId,
  required ManagementMessage message,
  required bool touch,
  required bool hasDetails,
  required Set<String> expandedTools,
  required Set<String> expandedToolGroups,
  required Map<String, ManagementToolDetail> toolDetails,
  required Future<ManagementToolDetail?> Function(String, ManagementToolCall)
  loadDetail,
  required void Function(bool opening, VoidCallback change) toggleRow,
  String? group,
  bool live = false,
}) {
  final key = 'tool-$sessionId-${message.tool!.key}';
  final open = expandedTools.contains(key);
  return ManagementToolLine(
    key: ValueKey(key),
    message: message,
    touch: touch,
    open: open,
    live: live,
    onTap: () => toggleRow(!open, () {
      if (group != null && !expandedToolGroups.contains(group)) {
        _remember(expandedToolGroups, group);
      }
      open ? expandedTools.remove(key) : _remember(expandedTools, key);
    }),
    details: message.tool!.id == null || !hasDetails
        ? null
        : (summary) => ManagementToolDetailView(
            key: ValueKey('detail-$key'),
            load: () => loadDetail(sessionId, message.tool!),
            updates: message.tool!.updates,
            initial: toolDetails[message.tool!.key],
            fallback: summary,
          ),
  );
}

Widget buildManagementToolRun({
  required String sessionId,
  required List<ManagementMessage> messages,
  required bool touch,
  required bool live,
  required Set<String> expandedTools,
  required Set<String> expandedToolGroups,
  required void Function(bool opening, VoidCallback change) toggleRow,
  required Widget Function(ManagementMessage message, String key) buildMessage,
  required Widget Function(
    ManagementMessage message, {
    String? group,
    bool live,
  })
  buildTool,
}) {
  final keys = [
    for (final m in messages)
      if (m.tool case final tool?) 'tool-$sessionId-${tool.key}',
  ];
  final anchor = keys.first;
  // Any existing member anchor keeps expansion when another call arrives or
  // earlier history is prepended. An open detail stays visible.
  final open = keys.any(
    (key) => expandedToolGroups.contains(key) || expandedTools.contains(key),
  );
  return ManagementToolRunLine(
    key: ValueKey('group-$anchor'),
    calls: messages,
    touch: touch,
    live: live,
    open: open,
    onTap: () => toggleRow(!open, () {
      if (open) {
        expandedToolGroups.removeAll(keys);
        expandedTools.removeAll(keys);
      } else {
        _remember(expandedToolGroups, anchor);
      }
    }),
    children: [
      for (final message in messages)
        message.tool == null
            ? buildMessage(message, message.key ?? anchor)
            : buildTool(message, group: anchor, live: live),
    ],
  );
}

Widget buildManagementWorkerCards({
  required ManagementBotWork work,
  required Iterable<ManagementAssignment> items,
  required Set<String> openReports,
  required bool canOpen,
  required bool canControl,
  required void Function(bool opening, VoidCallback change) toggleRow,
  required VoidCallback? Function(ManagementAssignment item) onOpen,
  required ValueChanged<ManagementAssignment> onReply,
  required ValueChanged<ManagementAssignment> onStop,
  required ValueChanged<ManagementAssignment> onHandNow,
}) => Column(
  crossAxisAlignment: CrossAxisAlignment.stretch,
  spacing: ManagementTranscriptRow.stepGap,
  children: [
    for (final item in items)
      ManagementAssignmentCard(
        key: ValueKey('worker-${item.id}'),
        item: item,
        waitingReason: work.waitingReasons[item.id],
        handNow: canControl ? () => onHandNow(item) : null,
        expanded: openReports.contains(item.id),
        onExpanded: (open) => toggleRow(open, () {
          open ? _remember(openReports, item.id) : openReports.remove(item.id);
        }),
        actions: (
          open: canOpen && item.tabId != null ? onOpen(item) : null,
          reply: canControl ? () => onReply(item) : null,
          stop: canControl && item.state.active ? () => onStop(item) : null,
        ),
      ),
  ],
);

Widget buildManagementChangedFiles({
  required String sessionId,
  required ManagementTranscriptRow row,
  required List<ManagementMessage> messages,
  required bool touch,
  required bool hasDetails,
  required Set<String> openChanges,
  required Map<String, ManagementToolDetail> toolDetails,
  required Future<ManagementToolDetail?> Function(String, ManagementToolCall)
  loadDetail,
  required void Function(bool opening, VoidCallback change) toggleRow,
}) {
  final files = managementChangedFiles(messages.getRange(row.start, row.end));
  String key(String path) => '$sessionId-${row.key}:$path';
  return ManagementChangedFilesCard(
    files: files,
    touch: touch,
    isOpen: (path) => openChanges.contains(key(path)),
    onToggle: (path) {
      final open = openChanges.contains(key(path));
      toggleRow(!open, () {
        open
            ? openChanges.remove(key(path))
            : _remember(openChanges, key(path));
      });
    },
    details: !hasDetails
        ? null
        : (item) => [
            for (final call in item.calls)
              if (call.id != null)
                ManagementToolDetailView(
                  key: ValueKey(
                    'change-$sessionId-${call.key}-${item.file.path}',
                  ),
                  load: () => loadDetail(sessionId, call),
                  updates: call.updates,
                  initial: toolDetails[call.key],
                  path: item.file.path,
                  fallback: const ManagementText('No details were kept.'),
                ),
          ],
  );
}

Widget buildManagementMessageRow(
  BuildContext context, {
  required ManagementMessage message,
  required String key,
  required bool touch,
  required bool localFiles,
  required bool branches,
  required bool canFork,
  required bool canControl,
  required Set<String> openThoughts,
  required Set<String> openPrompts,
  required Map<String, int> revealed,
  required void Function(bool opening, VoidCallback change) toggleRow,
  required ValueChanged<ManagementMessage> onFork,
  required ValueChanged<String> onQuote,
  required ValueChanged<ManagementMessage> onEdit,
  required ValueChanged<String> onShowMessage,
  required Widget Function(ManagementMessage message, String key)
  buildActionRow,
  bool endsAnswer = false,
  bool newest = false,
}) {
  final fork = (
    tooltip: message.kind == 'user' ? 'Fork before Here' : 'Fork from Here',
    icon: Icons.call_split,
    onPressed: () => onFork(message),
  );
  final quote = (
    tooltip: 'Quote',
    icon: Icons.format_quote,
    onPressed: () => onQuote(message.text),
  );
  switch (message.kind) {
    case 'thought':
      final open = openThoughts.contains(message.key);
      return ManagementThought(
        text: message.text,
        touch: touch,
        open: open,
        onTap: () => toggleRow(!open, () {
          open
              ? openThoughts.remove(message.key)
              : _remember(openThoughts, message.key!);
        }),
      );
    case 'notice':
      final open = openPrompts.contains(key);
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          ManagementReminderLine(
            reminder: message.reminder,
            touch: touch,
            open: open,
            onTap: () => toggleRow(!open, () {
              open ? openPrompts.remove(key) : _remember(openPrompts, key);
            }),
          ),
          if (open)
            Padding(
              padding: const EdgeInsets.only(left: 20, top: 4),
              child: SelectableText(
                message.text,
                style: Theme.of(context).textTheme.bodySmall,
              ),
            ),
        ],
      );
    case 'user':
      final open = openPrompts.contains(key);
      return ManagementUserBubble(
        localFiles: localFiles,
        attachments: message.attachments,
        project: message.project?.name,
        editorContext: message.editorContext,
        room: !message.fromRoom
            ? null
            : ManagementRoomOrigin(
                lead: message.roomLead,
                sent: message.sent ?? message.text,
                open: openPrompts.contains('$key:room'),
                onOpen: (value) => toggleRow(value, () {
                  value
                      ? _remember(openPrompts, '$key:room')
                      : openPrompts.remove('$key:room');
                }),
              ),
        actions: [
          if (branches)
            (
              tooltip: 'Edit and Send Again',
              icon: Icons.edit_outlined,
              onPressed: () => onEdit(message),
            ),
          if (canFork) fork,
        ],
        text: managementOwnAnswerWords(context, message.text),
        touch: touch,
        expanded: open,
        onExpanded: (value) => toggleRow(value, () {
          value ? _remember(openPrompts, key) : openPrompts.remove(key);
        }),
      );
    case 'assistant':
      final answer = message.key;
      return ManagementAnswer(
        text: message.text,
        touch: touch,
        newest: newest,
        actions: !endsAnswer
            ? null
            : [
                if (canControl) quote,
                if (canFork) fork,
                if (answer != null)
                  (
                    tooltip: 'Scroll to Top of Message',
                    icon: Icons.vertical_align_top,
                    onPressed: () => onShowMessage(answer),
                  ),
              ],
        shown: revealed[answer] ?? message.text.length,
        onShown: (count) {
          if (answer != null) revealed[answer] = count;
        },
      );
    case 'status' when message.actionId != null:
      return buildActionRow(message, key);
    default:
      return ManagementTranscriptLine(
        label: managementStatusText(context, message.text),
        icon: Icons.info_outline,
        touch: false,
      );
  }
}

/// A reviewed action where it happened. Its line opens to what was asked for
/// and what became of it.
Widget buildManagementActionRow(
  BuildContext context, {
  required ManagementMessage message,
  required String key,
  required bool fresh,
  required bool canReview,
  required ManagementScope? scope,
  required ManagementJson status,
  required ManagementJson view,
  required bool touch,
  required Set<String> openPrompts,
  required void Function(bool opening, VoidCallback change) toggleRow,
  required Widget Function(ManagementJson receipt, ManagementScope scope)
  buildReviewCard,
}) {
  ManagementJson? named(Object? rows) => fresh
      ? managementReviewRows(rows)
            .where((row) => row['actionId'] == message.actionId)
            .firstOrNull
      : null;
  final live = !canReview || scope == null ? null : named(status['actions']);
  final saved = named(view['recentActionReceipts']);
  final target = live?['action'];
  final kind = (target is Map ? target['kind'] : null) ?? saved?['actionKind'];
  final open = openPrompts.contains(key);
  final details = live != null || saved != null;
  final label = managementStatusText(context, message.text);
  return Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      ManagementTranscriptLine(
        key: ValueKey('management-action-${message.actionId}'),
        label: kind is String
            ? '${managementText(context, managementActionTitle(kind))} · $label'
            : label,
        icon: saved?['verifyBeforeRetry'] == true
            ? Icons.warning_amber
            : Icons.info_outline,
        touch: touch && details,
        open: details ? open : null,
        onTap: !details
            ? null
            : () => toggleRow(!open, () {
                open ? openPrompts.remove(key) : _remember(openPrompts, key);
              }),
      ),
      if (open && live != null) buildReviewCard(live, scope!),
      if (open && saved != null)
        Padding(
          padding: const EdgeInsets.only(left: 20, top: 4),
          child: SelectableText(
            managementReceiptText(context, saved),
            style: Theme.of(context).textTheme.bodySmall,
          ),
        ),
    ],
  );
}

/// The end of a running turn: what is happening now.
Widget? buildManagementActivityLine(
  BuildContext context, {
  required String sessionId,
  required bool sending,
  required bool live,
  required String phase,
  required bool waitingForPerson,
  required List<ManagementMessage> messages,
  required bool touch,
  required Set<String> openThoughts,
  required void Function(bool opening, VoidCallback change) toggleRow,
}) {
  if (!sending && !live) return null;
  final thoughts = live
      ? messages.sublist(managementLiveThoughts(messages))
      : const <ManagementMessage>[];
  final label = switch (phase) {
    'starting' || 'stopped' || 'stopping' || 'failed' => 'Starting Agent…',
    'cancelling' => 'Stopping…',
    _ when waitingForPerson => 'Waiting for your approval',
    _ when thoughts.isNotEmpty => 'Thinking…',
    _ => 'Working…',
  };
  final open = thoughts.any((m) => openThoughts.contains(m.key));
  return ManagementActivityLine(
    key: ValueKey('management-activity-$sessionId'),
    label: managementText(context, label),
    touch: touch,
    waiting: waitingForPerson,
    thought: [for (final m in thoughts) m.text.trim()].join('\n\n'),
    open: open,
    onTap: thoughts.isEmpty
        ? null
        : () => toggleRow(!open, () {
            for (final m in thoughts) {
              open
                  ? openThoughts.remove(m.key)
                  : _remember(openThoughts, m.key!);
            }
          }),
  );
}
