import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_adapter_labels.dart';
import 'management_localizations.dart';
import 'management_native_problem.dart';
import 'management_queue_cards.dart';
import 'management_receipt_archive.dart';
import 'management_turn_status.dart';

Widget buildManagementEmptyChatState({
  required bool listLoaded,
  required bool busy,
  required bool canControl,
  required VoidCallback onCreate,
}) => Center(
  child: Padding(
    padding: const EdgeInsets.all(16),
    child: Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        ManagementText(
          listLoaded
              ? 'Create a management session to get started.'
              : 'Loading management sessions…',
        ),
        const SizedBox(height: 10),
        FilledButton.icon(
          onPressed: busy || !listLoaded || !canControl ? null : onCreate,
          icon: const Icon(Icons.add),
          label: const ManagementText('New session'),
        ),
      ],
    ),
  ),
);

Widget buildManagementReceiptArchiveView(
  BuildContext context, {
  required String sessionId,
  required int selectionEpoch,
  required ManagementAgentClient client,
  required bool fresh,
  required bool canRead,
  required bool hasReceiptArchive,
  required VoidCallback onBack,
}) => Column(
  children: [
    Row(
      children: [
        IconButton(
          tooltip: managementText(context, 'Back to conversation'),
          icon: const Icon(Icons.arrow_back, size: 18),
          onPressed: onBack,
        ),
        const Expanded(child: ManagementText('Operation history')),
      ],
    ),
    const Divider(height: 1),
    Expanded(
      child: fresh && canRead && hasReceiptArchive
          ? SingleChildScrollView(
              padding: const EdgeInsets.all(10),
              child: ManagementReceiptArchive(
                key: ValueKey('receipt-archive-$sessionId-$selectionEpoch'),
                client: client,
                sessionId: sessionId,
              ),
            )
          : const Center(child: ManagementText('Reconnecting')),
    ),
  ],
);

Widget buildManagementChatStatusControls(
  BuildContext context, {
  required ManagementJson record,
  required ManagementJson status,
  required bool inlineSessionSelector,
  required bool quiet,
  required bool touch,
  required ButtonStyle compactIconStyle,
  required bool fresh,
  required bool settling,
  required bool archived,
  required bool recoveryRequired,
  required bool attempted,
  required bool canResume,
  required bool configPending,
  required bool busy,
  required bool canControl,
  required bool listed,
  required String phase,
  required String phaseLabel,
  required VoidCallback onRetry,
  required Widget Function() sessionMenu,
}) {
  final phaseText = managementText(
    context,
    fresh || settling ? phaseLabel : 'Reconnecting',
  );
  final statusText =
      "${managementProviderName(record['provider'])} · $phaseText${archived ? ' · ${managementText(context, 'archived')}' : ''}";
  return IconButtonTheme(
    data: IconButtonThemeData(style: touch ? null : compactIconStyle),
    child: Row(
      mainAxisSize: inlineSessionSelector || quiet
          ? MainAxisSize.min
          : MainAxisSize.max,
      children: [
        if (quiet) ...[
          // A chat that works as expected needs no word about it.
          if (archived || !fresh && !settling || phase == 'failed')
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 8),
              child: Text(
                archived ? managementText(context, 'archived') : phaseText,
                style: Theme.of(context).textTheme.bodySmall?.copyWith(
                  color: phase == 'failed' && fresh
                      ? Theme.of(context).colorScheme.error
                      : Theme.of(context).colorScheme.onSurfaceVariant,
                ),
              ),
            ),
        ] else if (inlineSessionSelector)
          Tooltip(
            message: statusText,
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 68),
              child: Text(
                archived ? managementText(context, 'archived') : phaseText,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: Theme.of(context).textTheme.labelSmall,
              ),
            ),
          )
        else
          Expanded(
            child: Text(
              statusText,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
          ),
        if (status['editorAssistant'] case {'autoAllow': true})
          Tooltip(
            message: managementText(
              context,
              'While this is on, the editor assistant changes files and runs '
              'commands without asking first.',
            ),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 4),
              child: ManagementText(
                'Without Asking',
                style: Theme.of(context).textTheme.labelSmall
                    ?.copyWith(color: Theme.of(context).colorScheme.tertiary),
              ),
            ),
          ),
        if (!quiet && status['mcpConnected'] == true)
          Tooltip(
            message: managementText(context, 'MCP connected'),
            child: const Icon(Icons.link, size: 16),
          ),
        if (!quiet &&
            fresh &&
            phase == 'ready' &&
            status.containsKey('configOptions') &&
            managementItems(status['configOptions']).isEmpty &&
            !configPending)
          Tooltip(
            message: managementText(context, 'Model selection unavailable'),
            child: const Icon(Icons.info_outline, size: 16),
          ),
        // The Host opens and closes Agents by itself. Only a failure needs
        // a person, and only to ask for another attempt.
        if (phase == 'failed' &&
            !archived &&
            !recoveryRequired &&
            (!attempted || canResume))
          FilledButton(
            style: touch
                ? null
                : FilledButton.styleFrom(
                    minimumSize: const Size(0, 28),
                    padding: const EdgeInsets.symmetric(horizontal: 6),
                    tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                  ),
            onPressed: busy || !fresh || !canControl ? null : onRetry,
            child: const ManagementText('Try Again'),
          ),
        if (!listed) sessionMenu(),
      ],
    ),
  );
}

List<Widget> buildManagementChatBanners(
  BuildContext context, {
  required ManagementJson record,
  required ManagementJson status,
  required ManagementSessionCache cache,
  required ManagementPendingPrompt? pendingPrompt,
  required bool single,
  required bool mobile,
  required bool canReview,
  required bool canControl,
  required bool fresh,
  required bool active,
  required bool busy,
  required bool archived,
  required bool native,
  required bool attempted,
  required bool canResume,
  required bool recoveryRequired,
  required String phase,
  required VoidCallback onDismissUnknownPrompt,
  required VoidCallback onRetrySave,
}) => [
  if (single && record['mcpEnabled'] == false)
    Padding(
      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
      child: ManagementText(
        'This chat was created without Alera tools. Start a new chat of this Bot to use them.',
        style: Theme.of(context).textTheme.bodySmall,
      ),
    ),
  if (recoveryRequired)
    const Padding(
      padding: EdgeInsets.all(8),
      child: ManagementText(
        'The original conversation creation is uncertain. Create a separate session instead of silently starting another.',
      ),
    ),
  // Known only from the Host, not while the connection is gone.
  if (fresh &&
      native &&
      attempted &&
      !canResume &&
      !active &&
      !archived &&
      !recoveryRequired)
    const Padding(
      padding: EdgeInsets.all(8),
      child: ManagementText(
        'This adapter cannot resume the original conversation. Saved history is read-only.',
      ),
    ),
  if (mobile && !canReview && (status['pendingApprovals'] as int? ?? 0) > 0)
    const Padding(
      padding: EdgeInsets.all(6),
      child: ManagementText('Pending review on the desktop.'),
    ),
  if (pendingPrompt != null && pendingPrompt.uncertain)
    Row(
      children: [
        Expanded(
          child: ManagementText(
            'Previous prompt outcome is unknown. Inspect the conversation before retrying.',
          ),
        ),
        TextButton(
          onPressed: fresh && !busy ? onDismissUnknownPrompt : null,
          child: const ManagementText('Dismiss warning'),
        ),
      ],
    ),
  if (!active &&
      status['shutdownOutcome'] is String &&
      status['shutdownOutcome'] != 'graceful')
    Padding(
      padding: const EdgeInsets.all(8),
      child: Text(
        managementText(
          context,
          'Adapter exit was not confirmed graceful: {outcome}. Native history may be incomplete; Your next message uses the original session only.',
          {
            'outcome': managementText(
              context,
              managementAdapterExitLabel(status['shutdownOutcome']),
            ),
          },
        ),
      ),
    ),
  if (phase == 'failed' && native && canResume)
    Padding(
      padding: const EdgeInsets.all(8),
      child: ManagementText(
        status['failureStage'] == 'sessionLoad'
            ? 'Original session could not be loaded. Saved history is retained; Try Again retries only that conversation.'
            : 'The original session is retained. Try Again retries only that conversation.',
      ),
    ),
  if (ManagementNativeProblem.of(status) case final problem?)
    Padding(
      padding: const EdgeInsets.all(8),
      child: ManagementNativeProblem(
        problem: problem,
        agent: managementProviderName(record['provider']),
        usesAdapter: status['connection'] == 'acp',
      ),
    )
  else if (status['error'] is String)
    Padding(
      padding: const EdgeInsets.all(8),
      child: Text(status['error'] as String),
    ),
  if (status['historyError'] == true)
    Row(
      children: [
        const Expanded(
          child: ManagementText('Some live history has not been saved.'),
        ),
        TextButton(
          onPressed: busy || active || !fresh || !canControl
              ? null
              : onRetrySave,
          child: const ManagementText('Retry save'),
        ),
      ],
    ),
  if (cache.historyGap || cache.historyPruned || cache.localLimit)
    Padding(
      padding: const EdgeInsets.all(6),
      child: ManagementText(
        cache.localLimit
            ? 'Local history window limit reached. Newest messages are retained.'
            : 'Some earlier history is unavailable or has been pruned.',
        style: Theme.of(context).textTheme.bodySmall,
      ),
    ),
];

List<Widget> buildManagementChatTray({
  required List<ManagementTask> tasks,
  required bool tasksOpen,
  required VoidCallback onToggleTasks,
  required ManagementJson status,
  required ManagementPromptQueue queue,
  required TextEditingController draft,
  required bool draftEmpty,
  required bool touch,
  required bool queueOpen,
  required VoidCallback onToggleQueue,
  required bool canSendNow,
  required void Function(int index) onSendNow,
  required void Function(int index) onEditQueued,
  required void Function(int index) onDeleteQueued,
  required VoidCallback onClearQueue,
  required bool canResume,
  required VoidCallback onResumeQueue,
}) => [
  if (tasks.any((task) => task.status != 'completed'))
    ManagementTasksTray(tasks: tasks, open: tasksOpen, onToggle: onToggleTasks),
  if (status['unread'] case final List<Object?> unread when unread.isNotEmpty)
    ManagementUnreadMessages(
      texts: [
        for (final item in unread.map(managementJson))
          [
            if (managementProjectRef(item['project']) case final about?)
              '# ${about.name}',
            item['text'] ?? '',
          ].join(' '),
      ],
    ),
  if (!queue.isEmpty)
    ListenableBuilder(
      listenable: draft,
      builder: (context, _) => ManagementQueueCards(
        queue: queue,
        touch: touch,
        open: queueOpen,
        onToggle: onToggleQueue,
        onSendNow: canSendNow ? onSendNow : null,
        onEdit: draftEmpty ? onEditQueued : null,
        onDelete: onDeleteQueued,
        onClear: onClearQueue,
        onResume: canResume ? onResumeQueue : null,
      ),
    ),
];
