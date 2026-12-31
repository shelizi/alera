import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_colors.dart';
import 'management_localizations.dart';
import 'management_remote_hosts.dart';
import 'management_worker_pill.dart';

/// The other computer some work belongs to: where it runs, or with [from] who
/// asked this one for it. Work of this computer has no label.
class ManagementHostLabel extends StatelessWidget {
  const ManagementHostLabel(this.name, {super.key, this.from = false});
  final String name;
  final bool from;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    return Container(
      margin: const EdgeInsets.symmetric(horizontal: 4),
      padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1),
      decoration: BoxDecoration(
        border: Border.all(color: colors.outlineVariant),
        borderRadius: BorderRadius.circular(6),
      ),
      // Not a Row: a crowded heading may leave less than the icon needs, which
      // is then cut instead of overflowing.
      child: Stack(
        children: [
          Positioned(
            left: 0,
            top: 0,
            bottom: 0,
            child: Center(
              child: Icon(
                Icons.computer_outlined,
                size: 12,
                color: colors.onSurfaceVariant,
              ),
            ),
          ),
          Padding(
            padding: const EdgeInsets.only(left: 16),
            child: Text(
              from
                  ? managementText(context, 'From {name}', {'name': name})
                  : name,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.labelMedium,
            ),
          ),
        ],
      ),
    );
  }
}

/// What is not known about work on another computer, or keeps it from being
/// stopped. Empty while everything is as its state says. With [messageId] it
/// is only about the files of that further message.
class ManagementRemoteState extends StatelessWidget {
  const ManagementRemoteState(this.item, {super.key, this.messageId});
  final ManagementAssignment item;
  final String? messageId;

  /// The files the work was given out with have its ID, and those an older
  /// Host names none for.
  static List<ManagementRemoteFile> _files(
    ManagementAssignment item,
    String? messageId,
  ) => [
    for (final file in item.remote?.files ?? const <ManagementRemoteFile>[])
      if (messageId == null
          ? file.messageId.isEmpty || file.messageId == item.id
          : file.messageId == messageId)
        file,
  ];

  static bool ofMessage(ManagementAssignment item, String messageId) =>
      _files(item, messageId).any((file) => !file.done);

  /// Whether the line about these files gives that reason already.
  static bool says(
    ManagementAssignment? item,
    String messageId,
    String problem,
  ) =>
      item != null &&
      _files(
        item,
        messageId,
      ).any((file) => file.state == 'failed' && file.problem == problem);

  static bool of(ManagementAssignment? item) => switch (item?.remote) {
    final remote? =>
      remote.stopping ||
          remote.model != null ||
          remote.effort != null ||
          remote.modelNote != null ||
          remote.stopProblem != null ||
          remote.contact != null ||
          remote.checking ||
          _maybeLost(item!) ||
          _files(item!, null).any((file) => !file.done) ||
          item.state == ManagementAssignmentState.unknown,
    null => false,
  };

  /// It was sent, and the other computer never confirmed it.
  static bool _maybeLost(ManagementAssignment item) =>
      item.state == ManagementAssignmentState.uncertain &&
      !item.remote!.arrived;

  @override
  Widget build(BuildContext context) {
    final remote = item.remote!;
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final local = MaterialLocalizations.of(context);
    final heard = item.updatedAt?.toLocal();
    final time = heard == null
        ? null
        : [
            if (!DateUtils.isSameDay(heard, DateTime.now()))
              local.formatShortMonthDay(heard),
            local.formatTimeOfDay(
              TimeOfDay.fromDateTime(heard),
              alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(
                context,
              ),
            ),
          ].join(' ');
    final files = _files(item, messageId);
    final totalFiles = files.length;
    final doneFiles = files.where((file) => file.done).length;
    final activeFile = files.where((file) => file.active).firstOrNull;
    final failedFiles = files.where((file) => file.state == 'failed').toList();
    final lines = [
      if (messageId == null) ...[
        if (_maybeLost(item))
          managementText(context, 'It is not known whether it arrived.'),
        if (remote.contact case final problem?) ...[
          if (time != null && remote.arrived)
            managementText(context, 'This is how it stood at {time}.', {
              'time': time,
            }),
          managementText(context, problem),
        ],
        if (_maybeLost(item) &&
            (remote.canCheck || remote.checking || remote.contact == null))
          managementText(
            context,
            'Alera keeps asking. It can be sent again once {name} says that it never got it.',
            {'name': remote.hostName},
          ),
        if (remote.checking && remote.arrived)
          managementText(context, 'Asking the Other Computer…'),
      ],
      if (activeFile != null && remote.contact == null)
        managementText(
          context,
          'Sending attachment {index}/{total} ({percent}%)',
          {
            'index': '${(doneFiles + 1).clamp(1, totalFiles)}',
            'total': '$totalFiles',
            'percent': '${(activeFile.progress * 100).round()}',
          },
        ),
      for (final file in failedFiles)
        if (file.problem case final problem?)
          managementText(context, problem)
        else
          managementText(context, '{name} could not be sent.', {
            'name': file.name,
          }),
      if (messageId == null) ...[
        if (item.state == ManagementAssignmentState.unknown)
          managementText(
            context,
            'This Alera does not know this state. Update it to see more.',
          ),
        if (remote.stopping) managementText(context, 'Stopping…'),
        if (remote.stopProblem case final problem? when !remote.stopping)
          // Also an accept or take back that failed, and what nobody can say
          // after a restart, which is no failure.
          if (problem.startsWith('Alera closed before it was finished'))
            managementText(context, problem)
          else
            managementText(
              context,
              'The last request did not go through: {reason}',
              {'reason': managementText(context, problem)},
            ),
      ],
    ];
    final chosen = messageId != null
        ? const <String>[]
        : [
            if (remote.model case final model?)
              managementText(context, 'Model: {model}', {'model': model}),
            if (remote.effort case final effort?)
              managementText(context, 'Thinking Level: {level}', {
                'level': managementEffortName(effort),
              }),
            if (remote.modelNote case final note?)
              managementText(context, note),
          ];
    final hasError = failedFiles.isNotEmpty;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: 4,
      children: [
        if (chosen.isNotEmpty)
          Text(
            chosen.join(' · '),
            key: ValueKey('management-remote-model-${item.id}'),
            style: theme.textTheme.bodySmall?.copyWith(
              color: colors.onSurfaceVariant,
            ),
          ),
        if (lines.isNotEmpty)
          Text(
            lines.join(' '),
            key: ValueKey('management-remote-state-${messageId ?? item.id}'),
            style: theme.textTheme.bodySmall?.copyWith(
              color: hasError ? colors.error : ManagementColors.waiting,
            ),
          ),
        if (activeFile != null)
          LinearProgressIndicator(
            value: activeFile.progress,
            minHeight: 3,
            color: colors.primary,
            backgroundColor: colors.surfaceContainerHighest,
          ),
      ],
    );
  }
}

/// Waiting state and per-file progress on the accepting computer (B).
class ManagementPeerIncomingFiles extends StatelessWidget {
  const ManagementPeerIncomingFiles(this.incoming, {super.key});
  final ManagementRemoteIncomingFiles incoming;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final total = incoming.files.length;
    final done = incoming.files.where((file) => file.done).length;
    final totalBytes = incoming.files.fold<int>(
      0,
      (sum, file) => sum + file.size,
    );
    final receivedBytes = incoming.files.fold<int>(
      0,
      (sum, file) => sum + file.sentBytes,
    );
    final progress = totalBytes <= 0
        ? 0.0
        : (receivedBytes / totalBytes).clamp(0.0, 1.0);
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: 4,
      children: [
        Text(
          managementText(context, 'Waiting for attachments ({done}/{total})', {
            'done': '$done',
            'total': '$total',
          }),
          style: theme.textTheme.bodySmall?.copyWith(
            color: ManagementColors.waiting,
          ),
        ),
        LinearProgressIndicator(
          value: progress,
          minHeight: 3,
          color: colors.primary,
          backgroundColor: colors.surfaceContainerHighest,
        ),
      ],
    );
  }
}

/// Its Terminal is on the other computer, so this only says where to look.
Future<void> showManagementRemotePlace(
  BuildContext context,
  ManagementAssignment item,
) {
  final remote = item.remote!;
  final locale = managementLocale(context);
  final theme = Theme.of(context);
  final place = [
    managementRemotePlace(remote.hostName, remote.projectName),
    item.workspaceName,
  ].where((part) => part.isNotEmpty).join(' / ');
  return showDialog<void>(
    context: context,
    builder: (context) => ManagementLocaleScope(
      locale: locale,
      child: Theme(
        data: theme,
        child: AlertDialog(
          title: ManagementText(
            'This Work Is on {name}',
            values: {'name': remote.hostName},
          ),
          content: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 420),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              spacing: 8,
              children: [
                SelectableText(place),
                ManagementText(
                  'Open Alera on {name} to see its Terminal, to answer it or to accept its work.',
                  values: {'name': remote.hostName},
                ),
              ],
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.of(context).pop(),
              child: const ManagementText('Close'),
            ),
          ],
        ),
      ),
    ),
  );
}

/// A worktree or an Agent another computer offers.
class ManagementRemoteChoice extends StatelessWidget {
  const ManagementRemoteChoice({
    super.key,
    required this.items,
    required this.chosen,
    required this.hint,
    required this.tooltip,
    required this.onChosen,
    this.touch = false,
  });
  final List<({String id, String name})> items;

  /// A finger chooses from a panel that comes from below, and nothing is cut.
  final bool touch;

  /// The name, or null while nothing is chosen.
  final String? chosen;
  final String hint;
  final String tooltip;
  final ValueChanged<String> onChosen;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final style = theme.textTheme.bodySmall?.copyWith(
      color: chosen == null ? theme.colorScheme.error : null,
    );
    final name = chosen ?? managementText(context, hint);
    if (touch) {
      return Tooltip(
        message: managementText(context, tooltip),
        child: InkWell(
          onTap: () => _choose(context),
          borderRadius: BorderRadius.circular(4),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 14),
            child: Text(name, style: style),
          ),
        ),
      );
    }
    return PopupMenuButton<String>(
      tooltip: managementText(context, tooltip),
      enabled: items.isNotEmpty,
      onSelected: onChosen,
      itemBuilder: (context) => [
        for (final item in items)
          PopupMenuItem(value: item.id, child: Text(item.name)),
      ],
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 4),
        child: Text(
          name,
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: style,
        ),
      ),
    );
  }

  Future<void> _choose(BuildContext context) async {
    final locale = managementLocale(context);
    // The keyboard would leave no room for the panel.
    FocusManager.instance.primaryFocus?.unfocus();
    final id = await showModalBottomSheet<String>(
      context: context,
      isScrollControlled: true,
      showDragHandle: true,
      builder: (sheet) => ManagementLocaleScope(
        locale: locale,
        child: ConstrainedBox(
          constraints: BoxConstraints(
            maxHeight: MediaQuery.sizeOf(sheet).height * 0.8,
          ),
          child: SafeArea(
            child: ListView(
              shrinkWrap: true,
              children: [
                Padding(
                  padding: const EdgeInsets.fromLTRB(16, 0, 16, 8),
                  child: ManagementText(
                    tooltip,
                    style: Theme.of(sheet).textTheme.titleSmall,
                  ),
                ),
                if (items.isEmpty)
                  const Padding(
                    padding: EdgeInsets.fromLTRB(16, 8, 16, 16),
                    child: ManagementText(
                      'The other computer offers nothing to choose here.',
                    ),
                  ),
                for (final item in items)
                  ListTile(
                    minTileHeight: 48,
                    title: Text(item.name),
                    onTap: () => Navigator.of(sheet).pop(item.id),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
    if (id != null) onChosen(id);
  }
}
