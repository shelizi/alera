import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/hover_builder.dart';
import 'package:alera_web/src/features/workbench/presentation/dense_field.dart';
import 'package:alera_web/src/features/workbench/presentation/highlighted_text.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The faint heading above a group of view options.
class const ViewOptionLabel(final String text, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Tr(
    text,
    style: Theme.of(context).textTheme.labelSmall?.copyWith(
      color: AleraTokens.foregroundFaint,
      fontWeight: .w600,
      letterSpacing: 0.4,
    ),
  );
}

/// Limits the list to some projects or tags: the chosen ones as chips, and the
/// others below a field to find them by name.
class const SidebarFilterSection({
  super.key,
  required final String title,

  /// What one of [options] is called, such as "project".
  required final String noun,
  required final List<({String id, String name})> options,
  required final Set<String> selected,
  required final double maxHeight,
  required final Widget leading,
  required final ValueChanged<Set<String>> onChanged,
}) extends StatefulWidget {
  @override
  State<SidebarFilterSection> createState() => _SidebarFilterSectionState();
}

class _SidebarFilterSectionState extends State<SidebarFilterSection> {
  final _search = TextEditingController();

  @override
  void dispose() {
    _search.dispose();
    super.dispose();
  }

  void _add(String id) {
    _search.clear();
    setState(() {});
    widget.onChanged({...widget.selected, id});
  }

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    final selected = widget.selected;
    final query = _search.text.trim();
    final names = {for (final option in widget.options) option.id: option.name};
    final available = [
      for (final option in widget.options)
        if (!selected.contains(option.id) &&
            option.name.toLowerCase().contains(query.toLowerCase()))
          option,
    ];
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Row(
          spacing: AleraTokens.space6,
          children: [
            ViewOptionLabel(widget.title),
            if (selected.isNotEmpty)
              Container(
                padding: const EdgeInsets.symmetric(
                  horizontal: AleraTokens.space6,
                  vertical: AleraTokens.space2,
                ),
                decoration: BoxDecoration(
                  color: AleraTokens.accentSubtle,
                  borderRadius: .circular(AleraTokens.radiusPill),
                ),
                child: Text(
                  '${selected.length}',
                  style: text.labelSmall?.copyWith(
                    color: AleraTokens.foregroundMuted,
                  ),
                ),
              ),
            const Spacer(),
            TextButton(
              onPressed: selected.isEmpty
                  ? null
                  : () => widget.onChanged(const {}),
              style: TextButton.styleFrom(
                foregroundColor: AleraTokens.foregroundMuted,
                padding: const EdgeInsets.symmetric(
                  horizontal: AleraTokens.space8,
                ),
                minimumSize: const Size(0, AleraTokens.space24),
                tapTargetSize: .shrinkWrap,
              ),
              child: Tr('Clear', style: text.labelSmall),
            ),
          ],
        ),
        if (selected.isNotEmpty) ...[
          const SizedBox(height: AleraTokens.space8),
          Wrap(
            spacing: AleraTokens.space6,
            runSpacing: AleraTokens.space6,
            children: [
              for (final id in selected)
                _Chip(
                  label: names[id] ?? id,
                  onRemove: () => widget.onChanged({...selected}..remove(id)),
                ),
            ],
          ),
        ],
        const SizedBox(height: AleraTokens.space8),
        DenseField(
          controller: _search,
          icon: LucideIcons.plus,
          hintText: context.tr('Add ${widget.noun}…'),
          onChanged: (_) => setState(() {}),
          onSubmitted: (_) {
            if (available.isNotEmpty) _add(available.first.id);
          },
        ),
        const SizedBox(height: AleraTokens.space8),
        if (available.isEmpty)
          Padding(
            padding: const EdgeInsets.symmetric(vertical: AleraTokens.space8),
            child: Text(
              query.isNotEmpty
                  ? context.tr('No ${widget.noun}s match "{query}"', {
                      'query': query,
                    })
                  : selected.isNotEmpty
                  ? context.tr('All ${widget.noun}s selected')
                  : context.tr('No ${widget.noun}s yet'),
              textAlign: .center,
              style: text.bodySmall?.copyWith(
                color: AleraTokens.foregroundFaint,
              ),
            ),
          )
        else
          ConstrainedBox(
            constraints: BoxConstraints(maxHeight: widget.maxHeight),
            child: SingleChildScrollView(
              child: Column(
                crossAxisAlignment: .stretch,
                children: [
                  for (final option in available)
                    _option(option.name, query, () => _add(option.id)),
                ],
              ),
            ),
          ),
      ],
    );
  }

  Widget _option(String name, String query, VoidCallback onPick) =>
      HoverBuilder(
        builder: (context, hovered) => InkWell(
          onTap: onPick,
          borderRadius: .circular(AleraTokens.radiusSm),
          child: AnimatedContainer(
            duration: AleraTokens.durationFast,
            padding: const EdgeInsets.symmetric(
              horizontal: AleraTokens.space8,
              vertical: AleraTokens.space6,
            ),
            decoration: BoxDecoration(
              color: hovered ? AleraTokens.surface : Colors.transparent,
              borderRadius: .circular(AleraTokens.radiusSm),
            ),
            child: Row(
              spacing: AleraTokens.space8,
              children: [
                widget.leading,
                Expanded(
                  child: HighlightedText(
                    name,
                    query: query,
                    style: Theme.of(context).textTheme.bodySmall
                        ?.copyWith(color: AleraTokens.foreground),
                  ),
                ),
              ],
            ),
          ),
        ),
      );
}

class const _Chip({
  required final String label,
  required final VoidCallback onRemove,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => HoverBuilder(
    builder: (context, hovered) => AnimatedContainer(
      duration: AleraTokens.durationFast,
      padding: const EdgeInsets.fromLTRB(
        AleraTokens.space8,
        AleraTokens.space2,
        AleraTokens.space4,
        AleraTokens.space2,
      ),
      decoration: BoxDecoration(
        color: hovered ? AleraTokens.surfaceElevated : AleraTokens.accentSubtle,
        borderRadius: .circular(AleraTokens.radiusPill),
        border: .all(color: AleraTokens.borderSubtle),
      ),
      child: Row(
        mainAxisSize: .min,
        spacing: AleraTokens.space4,
        children: [
          Flexible(
            child: Text(
              label,
              maxLines: 1,
              overflow: .ellipsis,
              style: Theme.of(context).textTheme.labelSmall
                  ?.copyWith(color: AleraTokens.foreground, fontWeight: .w500),
            ),
          ),
          Tooltip(
            message: context.tr('Remove {label}', {'label': label}),
            child: InkWell(
              onTap: onRemove,
              borderRadius: .circular(AleraTokens.radiusPill),
              child: const Padding(
                padding: EdgeInsets.all(AleraTokens.space2),
                child: Icon(
                  LucideIcons.x,
                  size: AleraTokens.iconSm,
                  color: AleraTokens.foregroundMuted,
                ),
              ),
            ),
          ),
        ],
      ),
    ),
  );
}
