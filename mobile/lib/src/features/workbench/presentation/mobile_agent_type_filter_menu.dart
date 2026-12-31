import 'dart:math' as math;

import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_dropdown_field.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:flutter/material.dart';

/// The Agent types of a list as one dropdown with several choices. The menu
/// stays open while types are checked. The browser client uses it too, so the
/// labels come from the caller.
class const MobileAgentTypeFilterMenu({
  super.key,
  required final List<AgentTypeFilterOption> options,
  required final ValueChanged<String> onToggle,
  required final VoidCallback onClear,
  required final Widget Function(String provider, double size) agentIcon,
  required final String keyPrefix,
  required final String allAgentsLabel,
  required final String allLabel,

  /// Names a choice of more than one type.
  required final String Function(int count) countLabel,
}) extends StatelessWidget {
  static const double _menuWidth = 280;

  @override
  Widget build(BuildContext context) {
    final selected = [
      for (final option in options)
        if (option.selected) option,
    ];
    final width = math.min(
      _menuWidth,
      MediaQuery.sizeOf(context).width - AleraTokens.space48 * 2,
    );
    return MenuAnchor(
      consumeOutsideTap: true,
      alignmentOffset: const Offset(0, AleraTokens.space4),
      style: MenuStyle(
        backgroundColor: const WidgetStatePropertyAll(AleraTokens.surface),
        shape: WidgetStatePropertyAll(
          RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
            side: const BorderSide(color: AleraTokens.border),
          ),
        ),
      ),
      menuChildren: [
        _row(
          context,
          key: ValueKey('$keyPrefix-clear'),
          width: width,
          label: allLabel,
          checked: selected.isEmpty,
          closes: true,
          onPressed: onClear,
        ),
        for (final option in options)
          _row(
            context,
            key: ValueKey('$keyPrefix-${option.key}'),
            width: width,
            leading: option.key == 'unknown'
                ? const Icon(
                    Icons.smart_toy_outlined,
                    size: AleraTokens.space16,
                  )
                : agentIcon(option.key, AleraTokens.space16),
            label: '${option.label} (${option.count})',
            checked: option.selected,
            closes: false,
            onPressed: () => onToggle(option.key),
          ),
      ],
      // Back closes the open menu instead of leaving the page.
      builder: (context, menu, _) => PopScope(
        canPop: !menu.isOpen,
        onPopInvokedWithResult: (didPop, _) {
          if (!didPop) menu.close();
        },
        child: AleraDropdownTrigger(
          key: ValueKey('$keyPrefix-menu'),
          label: switch (selected) {
            [] => allAgentsLabel,
            [final only] => only.label,
            _ => countLabel(selected.length),
          },
          tapHeight: AleraTokens.minTapTarget,
          onTap: () => menu.isOpen ? menu.close() : menu.open(),
        ),
      ),
    );
  }

  Widget _row(
    BuildContext context, {
    required Key key,
    required double width,
    required String label,
    required bool checked,
    required bool closes,
    required VoidCallback onPressed,
    Widget? leading,
  }) => Semantics(
    checked: checked,
    child: MenuItemButton(
      key: key,
      closeOnActivate: closes,
      style: const ButtonStyle(
        minimumSize: WidgetStatePropertyAll(Size(0, AleraTokens.minTapTarget)),
        padding: WidgetStatePropertyAll(
          EdgeInsets.symmetric(horizontal: AleraTokens.space12),
        ),
        visualDensity: VisualDensity.standard,
      ),
      onPressed: onPressed,
      child: SizedBox(
        width: width,
        child: Row(
          children: [
            SizedBox(width: AleraTokens.space16, child: leading),
            const SizedBox(width: AleraTokens.space8),
            Expanded(
              child: Text(
                label,
                style: Theme.of(context).textTheme.bodyMedium
                    ?.copyWith(color: AleraTokens.foreground),
              ),
            ),
            const SizedBox(width: AleraTokens.space8),
            SizedBox(
              width: AleraTokens.space16,
              child: checked
                  ? const Icon(
                      AleraIcons.check,
                      size: AleraTokens.space16,
                      color: AleraTokens.foreground,
                    )
                  : null,
            ),
          ],
        ),
      ),
    ),
  );
}
