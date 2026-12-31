import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_localizations.dart';

typedef ManagementOptionChoice = ({
  String value,
  String name,
  String description,
});

/// Something the Agent lets a person choose for the conversation.
class ManagementAgentOption {
  const ManagementAgentOption({
    required this.id,
    required this.name,
    required this.value,
    required this.choices,
    this.category,
  });
  final String id;
  final String name;
  final String value;
  final String? category;
  final List<ManagementOptionChoice> choices;

  bool get isModel => category == 'model' || id == 'model';
  bool get isEffort => category == 'thought_level';
  bool get isMode => category == 'mode' || id == 'mode';

  String get valueName =>
      choices.where((c) => c.value == value).firstOrNull?.name ?? value;

  static List<ManagementAgentOption> listFrom(Object? value) => [
    for (final item in managementItems(value))
      if (item case {
        'id': final String id,
        'name': final String name,
        'currentValue': final String current,
      })
        ManagementAgentOption(
          id: id,
          name: name,
          value: current,
          category: item['category'] as String?,
          choices: [
            for (final choice in managementItems(item['options']))
              if (choice case {
                'value': final String value,
                'name': final String name,
              })
                (
                  value: value,
                  name: name,
                  description: choice['description'] as String? ?? '',
                ),
          ],
        ),
  ];
}

IconData _modeIcon(ManagementOptionChoice mode) {
  final text = '${mode.value} ${mode.name}'.toLowerCase();
  bool has(List<String> words) => words.any(text.contains);
  if (has(['bypass', 'full', 'yolo', 'danger', 'dontask'])) {
    return Icons.gpp_maybe_outlined;
  }
  if (has(['plan', 'read'])) return Icons.checklist;
  if (has(['edit'])) return Icons.edit_note;
  if (has(['auto'])) return Icons.verified_user_outlined;
  return Icons.front_hand_outlined;
}

/// What the Agent may do without asking, as one quiet icon.
class ManagementModeButton extends StatelessWidget {
  const ManagementModeButton({
    super.key,
    required this.option,
    required this.touch,
    required this.onChosen,
  });
  final ManagementAgentOption option;
  final bool touch;

  /// Null while the Agent takes no changes.
  final ValueChanged<String>? onChosen;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.colorScheme.onSurfaceVariant;
    final current = option.choices
        .where((choice) => choice.value == option.value)
        .firstOrNull;
    final size = touch ? 40.0 : 28.0;
    return PopupMenuButton<String>(
      enabled: onChosen != null,
      tooltip: managementText(context, 'Permissions: {name}', {
        'name': option.valueName,
      }),
      constraints: const BoxConstraints(minWidth: 220, maxWidth: 288),
      position: PopupMenuPosition.over,
      itemBuilder: (context) => [
        for (final choice in option.choices)
          PopupMenuItem(
            value: choice.value,
            height: touch ? 48 : 32,
            child: Row(
              children: [
                SizedBox(
                  width: 16,
                  child: choice.value == option.value
                      ? const Align(
                          alignment: Alignment.centerLeft,
                          child: Icon(Icons.circle, size: 8),
                        )
                      : null,
                ),
                Icon(_modeIcon(choice), size: 14, color: muted),
                const SizedBox(width: 8),
                Flexible(
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(choice.name, style: theme.textTheme.bodyMedium),
                      if (choice.description.isNotEmpty)
                        Text(
                          choice.description,
                          maxLines: 2,
                          overflow: TextOverflow.ellipsis,
                          style: theme.textTheme.bodySmall?.copyWith(
                            color: muted,
                          ),
                        ),
                    ],
                  ),
                ),
              ],
            ),
          ),
      ],
      onSelected: onChosen,
      child: SizedBox.square(
        dimension: size,
        child: Icon(
          current == null ? Icons.front_hand_outlined : _modeIcon(current),
          size: touch ? 18 : 14,
          color: muted.withValues(alpha: onChosen == null ? 0.5 : 1),
        ),
      ),
    );
  }
}

/// The Agent, its model and how hard it thinks, in one line of text.
class ManagementModelPill extends StatelessWidget {
  const ManagementModelPill({
    super.key,
    required this.agent,
    required this.model,
    required this.effort,
    required this.tooltip,
    required this.touch,
    required this.onPressed,
    this.icon,
    this.wraps = false,
  });

  /// Shows the whole names, on as many lines as they need.
  final bool wraps;
  final Widget? icon;
  final String agent;
  final String? model;
  final String? effort;
  final String tooltip;
  final bool touch;
  final VoidCallback? onPressed;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.colorScheme.onSurfaceVariant;
    final small = theme.textTheme.bodySmall;
    return Tooltip(
      message: tooltip,
      child: TextButton(
        onPressed: onPressed,
        style: TextButton.styleFrom(
          minimumSize: Size(0, wraps ? 44 : (touch ? 40 : 24)),
          maximumSize: wraps ? Size.infinite : const Size(288, 40),
          padding: const EdgeInsets.symmetric(horizontal: 6),
          tapTargetSize: MaterialTapTargetSize.shrinkWrap,
          shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            icon ?? Icon(Icons.smart_toy_outlined, size: 12, color: muted),
            const SizedBox(width: 6),
            Flexible(
              child: Text(
                model ?? agent,
                maxLines: wraps ? null : 1,
                overflow: wraps ? null : TextOverflow.ellipsis,
                style: small?.copyWith(color: theme.colorScheme.onSurface),
              ),
            ),
            if (effort != null) ...[
              const SizedBox(width: 6),
              Flexible(
                child: Text(
                  effort!,
                  maxLines: wraps ? null : 1,
                  overflow: wraps ? null : TextOverflow.ellipsis,
                  style: small?.copyWith(color: muted),
                ),
              ),
            ],
            const SizedBox(width: 4),
            Icon(Icons.expand_more, size: 12, color: muted),
          ],
        ),
      ),
    );
  }
}
