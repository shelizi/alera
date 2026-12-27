import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/presentation/dense_field.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The rows for what is searched, in lower case. Only the visible ones are
/// built, so there can be hundreds.
typedef MenuRows = List<WidgetBuilder> Function(
  String search,
  VoidCallback close,
);

/// A button that opens a list with a search.
class const SearchMenu({
  super.key,
  required final Size size,
  required final MenuRows rows,
  required final Widget Function(BuildContext context, VoidCallback toggle)
  button,
}) extends StatefulWidget {
  @override
  State<SearchMenu> createState() => _SearchMenuState();
}

class _SearchMenuState extends State<SearchMenu> {
  final _menu = MenuController();
  final _search = TextEditingController();
  final _focus = FocusNode();

  @override
  void dispose() {
    _search.dispose();
    _focus.dispose();
    super.dispose();
  }

  void _toggle() {
    if (_menu.isOpen) return _menu.close();
    _search.clear();
    _menu.open();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _focus.requestFocus();
    });
  }

  @override
  Widget build(BuildContext context) => MenuAnchor(
    controller: _menu,
    menuChildren: [
      SizedBox.fromSize(
        size: widget.size,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space8),
          child: Column(
            crossAxisAlignment: .stretch,
            spacing: AleraTokens.space8,
            children: [
              DenseField(
                controller: _search,
                focusNode: _focus,
                hintText: 'Search branches',
                onChanged: (_) {},
              ),
              Expanded(
                child: ListenableBuilder(
                  listenable: _search,
                  builder: (context, _) => _list(context),
                ),
              ),
            ],
          ),
        ),
      ),
    ],
    builder: (context, _, _) => widget.button(context, _toggle),
  );

  Widget _list(BuildContext context) {
    final rows = widget.rows(_search.text.trim().toLowerCase(), _menu.close);
    return rows.isEmpty
        ? Padding(
            padding: const EdgeInsets.all(AleraTokens.space12),
            child: Tr(
              'No matching branches.',
              style: Theme.of(context).textTheme.bodySmall
                  ?.copyWith(color: AleraTokens.foregroundMuted),
            ),
          )
        : ListView.builder(
            primary: false,
            itemExtent: AleraWebTokens.menuRowHeight,
            itemCount: rows.length,
            itemBuilder: (context, index) => rows[index](context),
          );
  }
}

/// The text of a menu in a bar, with an arrow.
class const MenuLabel({
  super.key,
  required final String tooltip,
  required final String text,
  required final VoidCallback onTap,
}) extends StatelessWidget {
  static const _maxWidth = 220.0;

  @override
  Widget build(BuildContext context) => Tooltip(
    message: context.tr(tooltip),
    child: InkWell(
      borderRadius: .circular(AleraTokens.radiusSm),
      onTap: onTap,
      child: Padding(
        padding: const EdgeInsets.symmetric(
          horizontal: AleraTokens.space4,
          vertical: AleraTokens.space2,
        ),
        child: Row(
          mainAxisSize: .min,
          spacing: AleraTokens.space4,
          children: [
            Flexible(
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: _maxWidth),
                child: Text(
                  text,
                  maxLines: 1,
                  overflow: .ellipsis,
                  style: Theme.of(context).textTheme.labelMedium
                      ?.copyWith(color: AleraTokens.foregroundMuted),
                ),
              ),
            ),
            const Icon(
              LucideIcons.chevronDown,
              size: AleraWebTokens.iconMd,
              color: AleraTokens.foregroundMuted,
            ),
          ],
        ),
      ),
    ),
  );
}

/// One line of a [SearchMenu].
class const MenuChoice({
  super.key,
  required final String text,
  required final bool selected,
  required final VoidCallback onTap,

  /// Shown while it is not [selected].
  final Widget? icon,
  final Color? color,
  final String? tag,
  final Widget? trailing,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final style = Theme.of(context).textTheme;
    return Material(
      color: color ?? Colors.transparent,
      child: InkWell(
        onTap: onTap,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space8),
          child: Row(
            spacing: AleraTokens.space8,
            children: [
              SizedBox.square(
                dimension: AleraTokens.space16,
                child: selected
                    ? const Icon(
                        LucideIcons.check,
                        size: AleraTokens.space16,
                        color: AleraTokens.accent,
                      )
                    : icon,
              ),
              Expanded(
                child: Tooltip(
                  message: text,
                  child: Text(
                    text,
                    maxLines: 1,
                    overflow: .ellipsis,
                    style: style.bodySmall?.copyWith(
                      color: AleraTokens.foreground,
                    ),
                  ),
                ),
              ),
              if (tag case final tag?)
                Text(
                  tag,
                  style: style.labelSmall?.copyWith(color: AleraTokens.accent),
                ),
              ?trailing,
            ],
          ),
        ),
      ),
    );
  }
}
