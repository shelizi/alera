import 'dart:math' as math;

import 'package:flutter/material.dart';

import 'management_agent_type_filter.dart';

/// The Agent types of a list as one dropdown with several choices. The menu
/// stays open while types are checked. The labels come from the caller, and an
/// app with its own select field passes [trigger] and [menuStyle].
class AgentTypeFilterMenu extends StatelessWidget {
  const AgentTypeFilterMenu({
    super.key,
    required this.options,
    required this.onToggle,
    required this.onClear,
    this.agentIcon,
    required this.keyPrefix,
    required this.allAgentsLabel,
    required this.allLabel,
    required this.countLabel,
    this.trigger,
    this.menuStyle,
    this.checkIcon = Icons.check,
  });

  final List<AgentTypeFilterOption> options;
  final ValueChanged<String> onToggle;
  final VoidCallback onClear;
  final Widget Function(String provider, double size)? agentIcon;
  final String keyPrefix;
  final String allAgentsLabel;
  final String allLabel;

  /// Names a choice of more than one type.
  final String Function(int count) countLabel;

  /// The closed field. It must carry [key] and be at least 44 high.
  final Widget Function(Key key, String label, VoidCallback onTap)? trigger;
  final MenuStyle? menuStyle;
  final IconData checkIcon;

  static const double _menuWidth = 280;
  static const double _tapHeight = 44;

  @override
  Widget build(BuildContext context) {
    final selected = [
      for (final option in options)
        if (option.selected) option,
    ];
    final width = math.min(_menuWidth, MediaQuery.sizeOf(context).width - 96);
    return MenuAnchor(
      consumeOutsideTap: true,
      alignmentOffset: const Offset(0, 4),
      style: menuStyle,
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
            leading: option.key == 'unknown' || agentIcon == null
                ? const Icon(Icons.smart_toy_outlined, size: 16)
                : agentIcon!(option.key, 16),
            label: '${option.label} (${option.count})',
            checked: option.selected,
            closes: false,
            onPressed: () => onToggle(option.key),
          ),
      ],
      // Back closes the open menu instead of leaving the page.
      builder: (context, menu, _) {
        final key = ValueKey('$keyPrefix-menu');
        final label = switch (selected) {
          [] => allAgentsLabel,
          [final only] => only.label,
          _ => countLabel(selected.length),
        };
        void onTap() => menu.isOpen ? menu.close() : menu.open();
        return PopScope(
          canPop: !menu.isOpen,
          onPopInvokedWithResult: (didPop, _) {
            if (!didPop) menu.close();
          },
          child:
              trigger?.call(key, label, onTap) ??
              OutlinedButton(
                key: key,
                style: OutlinedButton.styleFrom(
                  minimumSize: const Size.fromHeight(_tapHeight),
                  padding: const EdgeInsets.symmetric(horizontal: 12),
                ),
                onPressed: onTap,
                child: Row(
                  children: [
                    Expanded(
                      child: Text(
                        label,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                    const SizedBox(width: 8),
                    const Icon(Icons.expand_more, size: 16),
                  ],
                ),
              ),
        );
      },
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
  }) {
    final theme = Theme.of(context);
    final color = theme.colorScheme.onSurface;
    return Semantics(
      checked: checked,
      child: MenuItemButton(
        key: key,
        closeOnActivate: closes,
        style: const ButtonStyle(
          minimumSize: WidgetStatePropertyAll(Size(0, _tapHeight)),
          padding: WidgetStatePropertyAll(EdgeInsets.symmetric(horizontal: 12)),
          visualDensity: VisualDensity.standard,
        ),
        onPressed: onPressed,
        child: SizedBox(
          width: width,
          child: Row(
            children: [
              SizedBox(width: 16, child: leading),
              const SizedBox(width: 8),
              Expanded(
                child: Text(
                  label,
                  style: theme.textTheme.bodyMedium?.copyWith(color: color),
                ),
              ),
              const SizedBox(width: 8),
              SizedBox(
                width: 16,
                child: checked ? Icon(checkIcon, size: 16, color: color) : null,
              ),
            ],
          ),
        ),
      ),
    );
  }
}
