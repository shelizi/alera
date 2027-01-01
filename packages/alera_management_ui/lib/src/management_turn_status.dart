import 'package:flutter/material.dart';

import 'management_colors.dart';
import 'management_localizations.dart';

typedef ManagementTask = ({String content, String status});

List<ManagementTask> managementTasks(Object? value) => [
  if (value is List)
    for (final item in value)
      if (item case {
        'content': final String content,
        'status': final String status,
      })
        (content: content, status: status),
];

/// The plan of the Agent (or an ordered lead todo list when [title] and
/// optional item callbacks are provided), above the composer.
class ManagementTasksTray extends StatelessWidget {
  const ManagementTasksTray({
    super.key,
    required this.tasks,
    required this.open,
    required this.onToggle,
    this.title = 'Tasks {done}/{count}',
    this.itemSubtitle,
    this.itemNote,
    this.itemTrailing,
    this.itemDetails,
    this.itemExpanded,
    this.onItemToggle,
    this.keyPrefix,
    this.showHeader = true,
    this.touch = false,
  });
  final List<ManagementTask> tasks;
  final bool open;
  final VoidCallback onToggle;
  final String title;
  final String? Function(int index, ManagementTask task)? itemSubtitle;

  /// A line under the title that shows also while the row is closed.
  final String? Function(int index, ManagementTask task)? itemNote;
  final Widget Function(int index, ManagementTask task)? itemTrailing;
  final String? Function(int index, ManagementTask task)? itemDetails;
  final bool Function(int index, ManagementTask task)? itemExpanded;
  final void Function(int index, ManagementTask task)? onItemToggle;
  final String? keyPrefix;
  final bool showHeader;

  /// Keeps the rows of a todo list high enough for a finger.
  final bool touch;

  @override
  Widget build(BuildContext context) {
    // The sign, the title, the arrow and the buttons of a todo share it.
    final line = touch ? kMinInteractiveDimension : 28.0;
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final done = tasks.where((task) => task.status == 'completed').length;
    final current =
        tasks.where((task) => task.status == 'in_progress').firstOrNull ??
        tasks.where((task) => task.status != 'completed').firstOrNull;
    final taskRows = <Widget>[
      if (open)
        for (final (index, task) in tasks.indexed)
          Builder(
            builder: (context) {
              final details = itemDetails?.call(index, task);
              final subtitle = itemSubtitle?.call(index, task);
              final note = itemNote?.call(index, task);
              final onToggle = onItemToggle;
              final todoRow = itemDetails != null && onToggle != null;
              final canExpand =
                  todoRow &&
                  ((details?.isNotEmpty ?? false) ||
                      (subtitle?.isNotEmpty ?? false) ||
                      (note?.isNotEmpty ?? false));
              final expanded =
                  canExpand && (itemExpanded?.call(index, task) ?? false);
              final sign = Icon(
                switch (task.status) {
                  'completed' => Icons.check_circle_outline,
                  'in_progress' => Icons.adjust,
                  _ => Icons.radio_button_unchecked,
                },
                size: 14,
                color: task.status == 'in_progress'
                    ? ManagementColors.working
                    : colors.onSurfaceVariant,
              );
              final item = Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  if (todoRow)
                    Padding(
                      padding: const EdgeInsets.only(right: 8),
                      child: SizedBox(
                        height: line,
                        child: Center(
                          widthFactor: 1,
                          child: Tooltip(
                            message: managementText(
                              context,
                              switch (task.status) {
                                'completed' => 'Completed',
                                'in_progress' => 'In Progress',
                                _ => 'Not Started',
                              },
                            ),
                            child: sign,
                          ),
                        ),
                      ),
                    )
                  else
                    Padding(
                      padding: const EdgeInsets.only(top: 2, right: 8),
                      child: sign,
                    ),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        ConstrainedBox(
                          constraints: BoxConstraints(
                            minHeight: todoRow ? line : 0,
                          ),
                          child: Align(
                            alignment: Alignment.centerLeft,
                            widthFactor: 1,
                            heightFactor: 1,
                            child: ExcludeSemantics(
                              // The label of the row names it already.
                              excluding: canExpand,
                              child: Text(
                                task.content,
                                maxLines: todoRow ? 1 : null,
                                overflow: todoRow
                                    ? TextOverflow.ellipsis
                                    : null,
                                style: theme.textTheme.bodySmall?.copyWith(
                                  color: task.status == 'completed'
                                      ? colors.onSurfaceVariant
                                      : null,
                                ),
                              ),
                            ),
                          ),
                        ),
                        if (note != null)
                          Text(
                            note,
                            maxLines: expanded ? null : 1,
                            overflow: expanded ? null : TextOverflow.ellipsis,
                            style: theme.textTheme.labelSmall?.copyWith(
                              color: colors.onSurfaceVariant,
                            ),
                          ),
                        if (expanded &&
                            details != null &&
                            details.isNotEmpty) ...[
                          const SizedBox(height: 8),
                          ManagementText(
                            'Details',
                            style: theme.textTheme.labelSmall?.copyWith(
                              color: colors.onSurfaceVariant,
                            ),
                          ),
                          Text(
                            details,
                            style: theme.textTheme.bodySmall?.copyWith(
                              color: colors.onSurfaceVariant,
                            ),
                          ),
                        ],
                        if ((!todoRow || expanded) && subtitle != null) ...[
                          const SizedBox(height: 8),
                          Text(
                            subtitle,
                            style: theme.textTheme.labelSmall?.copyWith(
                              color: colors.onSurfaceVariant,
                            ),
                          ),
                        ],
                      ],
                    ),
                  ),
                  if (canExpand) ...[
                    const SizedBox(width: 10),
                    SizedBox(
                      height: line,
                      child: Icon(
                        expanded ? Icons.expand_more : Icons.chevron_right,
                        size: 14,
                        color: colors.onSurfaceVariant,
                      ),
                    ),
                  ],
                ],
              );
              final content = canExpand
                  ? Expanded(
                      child: Semantics(
                        button: true,
                        explicitChildNodes: true,
                        expanded: expanded,
                        label: managementText(
                          context,
                          expanded
                              ? 'Hide details for {title}'
                              : 'Show details for {title}',
                          {'title': task.content},
                        ),
                        onTap: () => onToggle(index, task),
                        child: InkWell(
                          key: keyPrefix == null
                              ? null
                              : Key('$keyPrefix-item-$index'),
                          excludeFromSemantics: true,
                          onTap: () => onToggle(index, task),
                          child: item,
                        ),
                      ),
                    )
                  : Expanded(child: item);
              return Padding(
                padding: const EdgeInsets.symmetric(vertical: 2),
                child: Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    content,
                    if (itemTrailing?.call(index, task) case final trailing?)
                      if (todoRow)
                        SizedBox(
                          height: line,
                          child: Center(widthFactor: 1, child: trailing),
                        )
                      else
                        trailing,
                  ],
                ),
              );
            },
          ),
    ];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (showHeader)
          InkWell(
            key: keyPrefix == null ? null : Key('$keyPrefix-toggle'),
            onTap: onToggle,
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
              child: Row(
                children: [
                  ManagementText(
                    title,
                    values: {'done': done, 'count': tasks.length},
                    style: theme.textTheme.bodySmall?.copyWith(
                      color: colors.onSurface,
                      fontWeight: FontWeight.w500,
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                  const SizedBox(width: 10),
                  Expanded(
                    child: Text(
                      open ? '' : current?.content ?? '',
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: theme.textTheme.bodySmall?.copyWith(
                        color: colors.onSurfaceVariant,
                      ),
                    ),
                  ),
                  Icon(
                    open ? Icons.expand_more : Icons.chevron_right,
                    size: 14,
                    color: colors.onSurfaceVariant,
                  ),
                ],
              ),
            ),
          ),
        if (open)
          if (showHeader)
            ConstrainedBox(
              constraints: const BoxConstraints(maxHeight: 200),
              child: ListView(
                shrinkWrap: true,
                primary: false,
                padding: const EdgeInsets.fromLTRB(10, 0, 10, 8),
                children: taskRows,
              ),
            )
          else
            Padding(
              padding: const EdgeInsets.fromLTRB(10, 0, 10, 8),
              child: Column(mainAxisSize: MainAxisSize.min, children: taskRows),
            ),
      ],
    );
  }
}

/// How full the context of the Agent is.
class ManagementContextRing extends StatelessWidget {
  const ManagementContextRing({super.key, required this.usage});
  final Object? usage;

  @override
  Widget build(BuildContext context) {
    final value = usage;
    if (value is! Map) return const SizedBox.shrink();
    final used = value['used'];
    final size = value['size'];
    if (used is! int || size is! int || size <= 0) {
      return const SizedBox.shrink();
    }
    final share = (used / size).clamp(0.0, 1.0);
    final colors = Theme.of(context).colorScheme;
    final cost = value['cost'];
    final text = managementText(
      context,
      '{percent}% of the context left, {used} of {size} tokens used',
      {
        'percent': 100 - (share * 100).round(),
        'used': managementShortCount(used),
        'size': managementShortCount(size),
      },
    );
    return Tooltip(
      // A finger cannot rest on it.
      triggerMode: TooltipTriggerMode.tap,
      message: cost is Map && cost['amount'] is num
          ? '$text\n${cost['currency']} ${(cost['amount'] as num).toStringAsFixed(2)}'
          : text,
      child: Padding(
        padding: const EdgeInsets.all(8),
        child: SizedBox.square(
          dimension: 16,
          child: CircularProgressIndicator(
            value: share,
            strokeWidth: 2.5,
            backgroundColor: colors.outlineVariant,
            color: share > 0.9 ? ManagementColors.waiting : colors.primary,
          ),
        ),
      ),
    );
  }
}

/// Such as `186k`.
String managementShortCount(int count) => count < 1000
    ? '$count'
    : count < 1000000
    ? '${(count / 1000).round()}k'
    : '${(count / 1000000).toStringAsFixed(1)}M';
