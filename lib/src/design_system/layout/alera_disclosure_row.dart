import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:flutter/material.dart';

/// One line with a title and a short summary that opens [children] below it.
///
/// What needs the user's attention must be named in [summary] with
/// [needsAttention], so that a closed row never hides it. The controls in
/// [trailing] stay usable while the row is closed.
class const AleraDisclosureRow({
  super.key,
  required final String title,
  required final List<Widget> children,
  final String? summary,
  final bool needsAttention = false,
  final Widget? leading,
  final List<Widget> trailing = const <Widget>[],

  /// Opens the row, for example when a settings search points at its content.
  /// The user can still close it afterwards.
  final bool expand = false,

  /// Called when the user opens or closes the row.
  final ValueChanged<bool>? onOpenChanged,
}) extends StatefulWidget {
  @override
  State<AleraDisclosureRow> createState() => _AleraDisclosureRowState();
}

class _AleraDisclosureRowState extends State<AleraDisclosureRow> {
  late bool _open = widget.expand;

  /// Closed content stays in the tree once it was shown, so that text the user
  /// has not saved yet is not lost.
  late bool _built = widget.expand;

  @override
  void didUpdateWidget(AleraDisclosureRow oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.expand && !oldWidget.expand) {
      _open = true;
      _built = true;
    }
  }

  void _toggle() {
    setState(() {
      _open = !_open;
      _built = true;
    });
    widget.onOpenChanged?.call(_open);
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final summary = widget.summary;
    return Column(
      crossAxisAlignment: .stretch,
      children: <Widget>[
        Row(
          children: <Widget>[
            Expanded(
              child: Semantics(
                button: true,
                expanded: _open,
                child: InkWell(
                  onTap: _toggle,
                  mouseCursor: SystemMouseCursors.click,
                  child: ConstrainedBox(
                    constraints: const BoxConstraints(
                      minHeight: AleraTokens.space48,
                    ),
                    child: Padding(
                      padding: const EdgeInsets.symmetric(
                        horizontal: AleraTokens.space16,
                        vertical: AleraTokens.space8,
                      ),
                      child: Row(
                        children: <Widget>[
                          Icon(
                            _open
                                ? AleraIcons.chevronDown
                                : AleraIcons.chevronRight,
                            size: AleraTokens.iconLg,
                            color: AleraTokens.foregroundMuted,
                          ),
                          const SizedBox(width: AleraTokens.space8),
                          if (widget.leading case final leading?) ...<Widget>[
                            leading,
                            const SizedBox(width: AleraTokens.space8),
                          ],
                          Flexible(
                            child: Text(
                              context.tr(widget.title),
                              overflow: .ellipsis,
                              style: theme.textTheme.bodyMedium?.copyWith(
                                color: AleraTokens.foreground,
                                fontWeight: .w500,
                              ),
                            ),
                          ),
                          if (summary != null) ...<Widget>[
                            const SizedBox(width: AleraTokens.space12),
                            Expanded(
                              child: Text(
                                summary,
                                textAlign: .right,
                                // A reason has to stay readable while closed.
                                maxLines: widget.needsAttention ? 2 : 1,
                                overflow: .ellipsis,
                                style: theme.textTheme.bodySmall?.copyWith(
                                  color: widget.needsAttention
                                      ? AleraTokens.warning
                                      : AleraTokens.foregroundMuted,
                                ),
                              ),
                            ),
                          ],
                        ],
                      ),
                    ),
                  ),
                ),
              ),
            ),
            if (widget.trailing.isNotEmpty) ...<Widget>[
              ...widget.trailing,
              const SizedBox(width: AleraTokens.space16),
            ],
          ],
        ),
        if (_built)
          Offstage(
            offstage: !_open,
            child: ExcludeFocus(
              excluding: !_open,
              child: Padding(
                padding: const EdgeInsets.only(left: AleraTokens.space24),
                child: Column(
                  crossAxisAlignment: .stretch,
                  children: widget.children,
                ),
              ),
            ),
          ),
      ],
    );
  }
}
