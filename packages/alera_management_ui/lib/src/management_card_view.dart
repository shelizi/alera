import 'package:flutter/material.dart';

import 'management_cards.dart';
import 'management_colors.dart';
import 'management_localizations.dart';

/// A card of an Agent. Nothing here was checked by Alera, so it must not look
/// like a result of Alera or a question of it: no badges, no filled areas, no
/// buttons and no rows to press.
class ManagementCardView extends StatelessWidget {
  const ManagementCardView({
    super.key,
    required this.card,
    required this.source,
  });

  final ManagementCardBlock card;
  final String source;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.textTheme.labelSmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    final title = switch (card) {
      ManagementCard(:final title) => title,
      ManagementCardFallback(:final title) => title,
    };
    return Container(
      padding: const EdgeInsets.fromLTRB(10, 8, 10, 10),
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(6),
        border: Border.all(color: theme.colorScheme.outlineVariant),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: 8,
        children: [
          Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            spacing: 8,
            children: [
              Expanded(
                child: title == null
                    ? const SizedBox.shrink()
                    : Text(title, style: theme.textTheme.titleSmall),
              ),
              // Not a part of the message.
              SelectionContainer.disabled(
                child: ManagementText('From the Agent', style: muted),
              ),
            ],
          ),
          switch (card) {
            ManagementTableCard table => _table(context, [
              table.columns,
              ...table.rows,
            ]),
            ManagementCompareCard compare => _table(
              context,
              [
                ['', ...compare.options],
                for (final row in compare.rows) [row.label, ...row.values],
              ],
              best: (row, column) =>
                  row > 0 && compare.rows[row - 1].best == column - 1,
            ),
            ManagementProgressCard progress => _progress(context, progress),
            ManagementStatsCard stats => _stats(context, stats, muted),
            ManagementStepsCard steps => _steps(context, steps, muted),
            ManagementCardFallback fallback => _Fallback(
              text: fallback.text,
              source: source,
            ),
          },
        ],
      ),
    );
  }

  /// The first row names the columns.
  Widget _table(
    BuildContext context,
    List<List<String>> rows, {
    bool Function(int row, int column)? best,
  }) {
    final colors = Theme.of(context).colorScheme;
    final words = Theme.of(context).textTheme.bodySmall;
    return SingleChildScrollView(
      scrollDirection: Axis.horizontal,
      child: Table(
        defaultColumnWidth: const IntrinsicColumnWidth(),
        border: TableBorder(
          horizontalInside: BorderSide(color: colors.outlineVariant),
        ),
        children: [
          for (final (row, cells) in rows.indexed)
            TableRow(
              children: [
                for (final (column, cell) in cells.indexed)
                  Padding(
                    padding: const EdgeInsets.fromLTRB(0, 4, 16, 4),
                    child: ConstrainedBox(
                      constraints: const BoxConstraints(maxWidth: 280),
                      child: Text(
                        cell,
                        style: words?.copyWith(
                          color: row == 0 ? colors.onSurfaceVariant : null,
                          fontWeight: best?.call(row, column) ?? false
                              ? FontWeight.w700
                              : null,
                        ),
                      ),
                    ),
                  ),
              ],
            ),
        ],
      ),
    );
  }

  Widget _progress(BuildContext context, ManagementProgressCard card) {
    final theme = Theme.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: 8,
      children: [
        for (final item in card.items)
          Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: 4,
            children: [
              Row(
                spacing: 8,
                children: [
                  Expanded(
                    child: _marked(
                      context,
                      item.state,
                      Text(item.label, style: theme.textTheme.bodySmall),
                    ),
                  ),
                  Text(
                    managementPercent(item.value),
                    style: theme.textTheme.bodySmall,
                  ),
                ],
              ),
              LinearProgressIndicator(
                value: item.value / 100,
                minHeight: 3,
                color: theme.colorScheme.onSurfaceVariant,
                backgroundColor: theme.colorScheme.outlineVariant,
              ),
            ],
          ),
      ],
    );
  }

  Widget _stats(
    BuildContext context,
    ManagementStatsCard card,
    TextStyle? muted,
  ) => Wrap(
    spacing: 20,
    runSpacing: 10,
    children: [
      for (final item in card.items)
        ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 280),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisSize: MainAxisSize.min,
            children: [
              _marked(context, item.state, Text(item.label, style: muted)),
              Text(item.value, style: Theme.of(context).textTheme.titleMedium),
              if (item.note case final note?) Text(note, style: muted),
            ],
          ),
        ),
    ],
  );

  Widget _steps(
    BuildContext context,
    ManagementStepsCard card,
    TextStyle? muted,
  ) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    spacing: 6,
    children: [
      for (final (index, item) in card.items.indexed)
        Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          spacing: 8,
          children: [
            SizedBox(width: 20, child: Text('${index + 1}.', style: muted)),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  _marked(
                    context,
                    item.state,
                    Text(
                      item.label,
                      style: Theme.of(context).textTheme.bodySmall,
                    ),
                  ),
                  if (item.detail case final detail?)
                    Text(detail, style: muted),
                ],
              ),
            ),
          ],
        ),
    ],
  );

  /// A small dot in the color of the state before [words].
  Widget _marked(
    BuildContext context,
    ManagementCardState state,
    Widget words,
  ) {
    final (color, name) = switch (state) {
      ManagementCardState.ok => (ManagementColors.done, 'OK'),
      ManagementCardState.warn => (ManagementColors.waiting, 'Warning'),
      ManagementCardState.error => (
        Theme.of(context).colorScheme.error,
        'Error',
      ),
      ManagementCardState.none => (null, ''),
    };
    if (color == null) return words;
    return Row(
      mainAxisSize: MainAxisSize.min,
      spacing: 6,
      children: [
        Semantics(
          label: managementText(context, name),
          child: Container(
            width: 7,
            height: 7,
            decoration: BoxDecoration(color: color, shape: BoxShape.circle),
          ),
        ),
        Flexible(child: words),
      ],
    );
  }
}

class _Fallback extends StatefulWidget {
  const _Fallback({required this.text, required this.source});
  final String? text;
  final String source;
  @override
  State<_Fallback> createState() => _FallbackState();
}

class _FallbackState extends State<_Fallback> {
  bool _open = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.textTheme.labelSmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: 6,
      children: [
        if (widget.text case final text?)
          Text(text, style: theme.textTheme.bodySmall),
        SelectionContainer.disabled(
          child: InkWell(
            onTap: () => setState(() => _open = !_open),
            child: ManagementText(
              _open ? 'Hide Source' : 'Show Source',
              style: muted,
            ),
          ),
        ),
        if (_open)
          SingleChildScrollView(
            scrollDirection: Axis.horizontal,
            child: Text(
              widget.source,
              style: theme.textTheme.bodySmall?.copyWith(
                fontFamily: 'monospace',
              ),
            ),
          ),
      ],
    );
  }
}
