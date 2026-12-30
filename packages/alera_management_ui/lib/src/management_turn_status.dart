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
    this.itemTrailing,
    this.keyPrefix,
  });
  final List<ManagementTask> tasks;
  final bool open;
  final VoidCallback onToggle;
  final String title;
  final String? Function(int index, ManagementTask task)? itemSubtitle;
  final Widget Function(int index, ManagementTask task)? itemTrailing;
  final String? keyPrefix;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final done = tasks.where((task) => task.status == 'completed').length;
    final current =
        tasks.where((task) => task.status == 'in_progress').firstOrNull ??
        tasks.where((task) => task.status != 'completed').firstOrNull;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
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
          ConstrainedBox(
            constraints: const BoxConstraints(maxHeight: 200),
            child: ListView(
              shrinkWrap: true,
              primary: false,
              padding: const EdgeInsets.fromLTRB(10, 0, 10, 8),
              children: [
                for (final (index, task) in tasks.indexed)
                  Padding(
                    padding: const EdgeInsets.symmetric(vertical: 2),
                    child: Row(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Padding(
                          padding: const EdgeInsets.only(top: 2, right: 8),
                          child: Icon(
                            switch (task.status) {
                              'completed' => Icons.check_circle_outline,
                              'in_progress' => Icons.adjust,
                              _ => Icons.radio_button_unchecked,
                            },
                            size: 14,
                            color: task.status == 'in_progress'
                                ? ManagementColors.working
                                : colors.onSurfaceVariant,
                          ),
                        ),
                        Expanded(
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              Text(
                                task.content,
                                style: theme.textTheme.bodySmall?.copyWith(
                                  color: task.status == 'completed'
                                      ? colors.onSurfaceVariant
                                      : null,
                                ),
                              ),
                              if (itemSubtitle?.call(index, task)
                                  case final subtitle?)
                                Text(
                                  subtitle,
                                  style: theme.textTheme.labelSmall?.copyWith(
                                    color: colors.onSurfaceVariant,
                                  ),
                                ),
                            ],
                          ),
                        ),
                        if (itemTrailing?.call(index, task)
                            case final trailing?)
                          trailing,
                      ],
                    ),
                  ),
              ],
            ),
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
