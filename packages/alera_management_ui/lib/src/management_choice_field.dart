import 'package:flutter/material.dart';

import 'management_agent_picker.dart';
import 'management_localizations.dart';
import 'management_transcript_line.dart';

typedef ManagementChoice = ({
  String value,
  String name,
  String detail,
  Widget? icon,
});

/// A dropdown whose list can explain its entries and be searched.
class ManagementChoiceField extends StatelessWidget {
  const ManagementChoiceField({
    super.key,
    required this.name,
    required this.label,
    required this.shown,
    required this.value,
    required this.choices,
    required this.changes,
    required this.touch,
    required this.onChosen,
    this.icon,
  });

  /// Starts the keys of the entries.
  final String name;
  final String label;

  /// What the closed field says.
  final String shown;
  final Widget? icon;
  final String? value;

  /// Read again with [changes], also while the list is open.
  final List<ManagementChoice> Function() choices;
  final Listenable changes;
  final bool touch;

  /// Null while there is nothing to choose.
  final ValueChanged<String>? onChosen;

  Future<void> _open(BuildContext context) => showManagementPopover(
    context,
    width: (context.findRenderObject()! as RenderBox).size.width,
    dropdown: true,
    builder: (popover) => ListenableBuilder(
      listenable: changes,
      builder: (_, _) => _ChoiceList(
        name: name,
        choices: choices(),
        value: value,
        touch: touch,
        onChosen: (value) {
          Navigator.pop(popover);
          onChosen?.call(value);
        },
      ),
    ),
  );

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    final enabled = onChosen != null;
    return Semantics(
      button: true,
      enabled: enabled,
      child: InkWell(
        onTap: enabled ? () => _open(context) : null,
        borderRadius: BorderRadius.circular(8),
        child: InputDecorator(
          decoration: InputDecoration(
            labelText: managementText(context, label),
            enabled: enabled,
            suffixIcon: const Icon(Icons.expand_more, size: 18),
          ),
          child: Row(
            children: [
              if (icon != null) ...[icon!, const SizedBox(width: 8)],
              Expanded(
                child: Text(
                  shown,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: managementBody(
                    context,
                  ).copyWith(color: enabled ? null : colors.onSurfaceVariant),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _ChoiceList extends StatefulWidget {
  const _ChoiceList({
    required this.name,
    required this.choices,
    required this.value,
    required this.touch,
    required this.onChosen,
  });
  final String name;
  final List<ManagementChoice> choices;
  final String? value;
  final bool touch;
  final ValueChanged<String> onChosen;

  @override
  State<_ChoiceList> createState() => _ChoiceListState();
}

class _ChoiceListState extends State<_ChoiceList> {
  String _query = '';

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final searches = widget.choices.length > 8;
    final wanted = _query.trim().toLowerCase();
    final found = [
      for (final choice in widget.choices)
        if ('${choice.name} ${choice.value}'.toLowerCase().contains(wanted))
          choice,
    ];
    return Material(
      color: colors.secondaryContainer,
      elevation: 8,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(12),
        side: BorderSide(color: colors.outline),
      ),
      clipBehavior: Clip.antiAlias,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (searches) ...[
            TextField(
              key: const Key('management-choice-search'),
              autofocus: !widget.touch,
              style: managementBody(context),
              decoration: InputDecoration(
                hintText: managementText(context, 'Search models…'),
                isDense: true,
                filled: false,
                border: InputBorder.none,
                enabledBorder: InputBorder.none,
                focusedBorder: InputBorder.none,
                contentPadding: const EdgeInsets.all(10),
              ),
              onChanged: (value) => setState(() => _query = value),
              onSubmitted: (_) {
                if (wanted.isNotEmpty && found.isNotEmpty) {
                  widget.onChosen(found.first.value);
                }
              },
            ),
            Divider(height: 1, color: colors.outlineVariant),
          ],
          Flexible(
            child: SingleChildScrollView(
              primary: false,
              padding: const EdgeInsets.all(4),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  if (found.isEmpty)
                    Padding(
                      padding: const EdgeInsets.all(8),
                      child: ManagementText(
                        'No models match your search.',
                        style: theme.textTheme.bodySmall,
                      ),
                    ),
                  for (final choice in found)
                    _row(context, choice, !searches && choice == found.first),
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget _row(BuildContext context, ManagementChoice choice, bool first) {
    final theme = Theme.of(context);
    final muted = theme.colorScheme.onSurfaceVariant;
    final current = choice.value == widget.value;
    return Semantics(
      selected: current,
      child: InkWell(
        key: ValueKey('${widget.name}-${choice.value}'),
        // Lets the arrow keys and Enter work at once.
        autofocus: first && !widget.touch,
        onTap: () => widget.onChosen(choice.value),
        borderRadius: BorderRadius.circular(8),
        child: Container(
          constraints: BoxConstraints(minHeight: widget.touch ? 44 : 32),
          padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
          child: Row(
            children: [
              if (choice.icon != null) ...[
                choice.icon!,
                const SizedBox(width: 8),
              ],
              Expanded(
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      choice.name,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: managementBody(context),
                    ),
                    if (choice.detail.isNotEmpty)
                      Text(
                        choice.detail,
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                        style: theme.textTheme.bodySmall?.copyWith(
                          color: muted,
                        ),
                      ),
                  ],
                ),
              ),
              if (current) Icon(Icons.check, size: 14, color: muted),
            ],
          ),
        ),
      ),
    );
  }
}
