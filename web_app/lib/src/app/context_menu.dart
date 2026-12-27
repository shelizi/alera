import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// One line of a context menu, or a divider when it has no label.
class const MenuEntry({
  required final String label,
  required final IconData icon,

  /// Drawn instead of [icon].
  final Widget? glyph,

  /// Null shows the entry as unavailable.
  required final VoidCallback? onSelected,
}) {
  /// A setting that is on or off.
  MenuEntry.checked({
    required String label,
    required bool checked,
    required VoidCallback onSelected,
  }) : this(
         label: label,
         icon: LucideIcons.check,
         glyph: checked
             ? null
             : const SizedBox.square(dimension: AleraTokens.space16),
         onSelected: onSelected,
       );

  static const MenuEntry divider = MenuEntry(
    label: '',
    icon: Icons.remove,
    onSelected: null,
  );

  bool get isDivider => label.isEmpty;
}

/// Opens a desktop-style menu at [position], given in global coordinates.
Future<void> showContextMenu(
  BuildContext context,
  Offset position,
  List<MenuEntry> entries,
) async {
  final area =
      Navigator.of(context).overlay!.context.findRenderObject()! as RenderBox;
  final selected = await showMenu<MenuEntry>(
    context: context,
    constraints: const BoxConstraints(
      minWidth: AleraWebTokens.contextMenuWidth,
    ),
    position: .fromRect(position & Size.zero, Offset.zero & area.size),
    items: [
      for (final entry in entries)
        if (entry.isDivider)
          const PopupMenuDivider(height: AleraTokens.space8)
        else
          PopupMenuItem(
            value: entry,
            enabled: entry.onSelected != null,
            height: AleraWebTokens.menuRowHeight,
            padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space8),
            child: Row(
              spacing: AleraTokens.space8,
              children: [
                entry.glyph ??
                    Icon(
                      entry.icon,
                      size: AleraTokens.space16,
                      color: entry.onSelected == null
                          ? AleraTokens.foregroundFaint
                          : AleraTokens.foregroundMuted,
                    ),
                Tr(entry.label),
              ],
            ),
          ),
    ],
  );
  selected?.onSelected?.call();
}

/// Opens the menu below the widget of [context], as a button does.
Future<void> showMenuBelow(BuildContext context, List<MenuEntry> entries) {
  final box = context.findRenderObject()! as RenderBox;
  return showContextMenu(
    context,
    box.localToGlobal(box.size.bottomLeft(Offset.zero)),
    entries,
  );
}
