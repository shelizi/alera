import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/design_system/menus/alera_dropdown_entry.dart';
import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:flutter/material.dart';

typedef ManagementBotAction<T> = ({
  T value,
  String label,
  IconData icon,
  bool enabled,
});

/// A compact sidebar row: click opens, hover or right-click shows actions.
class ManagementBotRow<T> extends StatefulWidget {
  const ManagementBotRow({
    super.key,
    required this.leading,
    required this.title,
    required this.presence,
    required this.selected,
    required this.actions,
    required this.onAction,
    required this.onTap,
    this.trailing,
    this.tooltip,
    this.muted = false,
    this.busy = false,
    this.indent = 0,
  });

  final Widget leading;
  final String title;
  final ManagementBotPresence presence;
  final bool selected;
  final List<ManagementBotAction<T>> actions;
  final ValueChanged<T> onAction;
  final VoidCallback? onTap;
  final Widget? trailing;
  final String? tooltip;
  final bool muted;
  final bool busy;
  final double indent;

  @override
  State<ManagementBotRow<T>> createState() => _ManagementBotRowState<T>();
}

class _ManagementBotRowState<T> extends State<ManagementBotRow<T>> {
  bool _hovered = false;
  bool _focused = false;

  Future<void> _menu(Offset position) async {
    final overlay = Overlay.of(context).context.findRenderObject()!;
    final chosen = await showMenu<T>(
      context: context,
      position: RelativeRect.fromRect(
        position & Size.zero,
        Offset.zero & (overlay as RenderBox).size,
      ),
      constraints: const BoxConstraints(minWidth: AleraTokens.contextMenuWidth),
      color: AleraTokens.surface,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
        side: const BorderSide(color: AleraTokens.border),
      ),
      items: [
        for (final action in widget.actions)
          AleraDropdownEntry<T>(
            value: action.value,
            label: action.label,
            enabled: action.enabled,
            leading: Icon(
              action.icon,
              size: AleraTokens.iconMd,
              color: AleraTokens.foregroundMuted,
            ),
          ),
      ],
    );
    if (chosen != null && mounted) widget.onAction(chosen);
  }

  @override
  Widget build(BuildContext context) {
    final status = switch (widget.presence) {
      ManagementBotPresence.idle => null,
      ManagementBotPresence.working => 'Working',
      ManagementBotPresence.needsYou => 'Needs You',
    };
    final showActions = _hovered || _focused || widget.selected;
    final row = Semantics(
      button: true,
      selected: widget.selected,
      child: InkWell(
        borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
        onTap: widget.onTap,
        onHover: (value) => setState(() => _hovered = value),
        onFocusChange: (value) => setState(() => _focused = value),
        onSecondaryTapUp: (details) => _menu(details.globalPosition),
        child: Ink(
          height: AleraTokens.space32,
          padding: EdgeInsets.only(
            left: AleraTokens.space6 + widget.indent,
            right: AleraTokens.space2,
          ),
          decoration: BoxDecoration(
            color: widget.selected ? AleraTokens.accentSubtle : null,
            borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
          ),
          child: Row(
            children: [
              widget.leading,
              const SizedBox(width: AleraTokens.space8),
              Expanded(
                child: Text(
                  widget.title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: Theme.of(context).textTheme.bodyMedium?.copyWith(
                    color: widget.muted
                        ? AleraTokens.foregroundFaint
                        : AleraTokens.foreground,
                  ),
                ),
              ),
              if (widget.busy)
                Text(
                  context.tr('Opening…'),
                  style: Theme.of(context).textTheme.labelSmall,
                )
              else if (status != null)
                Text(
                  context.tr(status),
                  style: Theme.of(context).textTheme.labelSmall?.copyWith(
                    color: widget.presence == ManagementBotPresence.needsYou
                        ? AleraTokens.warning
                        : AleraTokens.foregroundMuted,
                  ),
                ),
              ?widget.trailing,
              if (showActions)
                Builder(
                  builder: (anchor) => AleraIconButton(
                    tooltip: 'More Actions',
                    icon: AleraIcons.more,
                    minSize: AleraTokens.space24,
                    onPressed: () {
                      final box = anchor.findRenderObject()! as RenderBox;
                      _menu(box.localToGlobal(box.size.bottomLeft(.zero)));
                    },
                  ),
                ),
            ],
          ),
        ),
      ),
    );
    final tooltip = widget.tooltip;
    return tooltip == null || tooltip.isEmpty
        ? row
        : Tooltip(
            message: tooltip,
            waitDuration: const Duration(milliseconds: 600),
            child: row,
          );
  }
}
