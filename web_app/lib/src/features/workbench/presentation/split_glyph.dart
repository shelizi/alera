import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/context_menu.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/domain/pane_layout.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// One menu line for each of [sides]. Null [onSplit] shows them as unavailable.
List<MenuEntry> splitEntries(
  List<PaneSide> sides,
  ValueChanged<PaneSide>? onSplit,
) => [
  for (final side in sides)
    .new(
      label: side.label,
      icon: LucideIcons.columns2,
      glyph: SplitGlyph(side, enabled: onSplit != null),
      onSelected: onSplit == null ? null : () => onSplit(side),
    ),
];

/// A pane with the part filled where the new one goes.
class const SplitGlyph(
  final PaneSide side, {
  super.key,
  final bool enabled = true,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => SizedBox.square(
    dimension: AleraTokens.space16,
    child: Center(
      child: Container(
        width: AleraWebTokens.iconMd,
        height: AleraWebTokens.iconMd,
        clipBehavior: .antiAlias,
        decoration: BoxDecoration(
          borderRadius: .circular(AleraTokens.radiusSm),
        ),
        foregroundDecoration: BoxDecoration(
          borderRadius: .circular(AleraTokens.radiusSm),
          border: .all(
            color: enabled
                ? AleraTokens.foregroundMuted
                : AleraTokens.foregroundFaint,
          ),
        ),
        child: FractionallySizedBox(
          alignment: switch (side) {
            .left => .centerLeft,
            .right => .centerRight,
            .up => .topCenter,
            .down => .bottomCenter,
          },
          widthFactor: side.horizontal ? 0.4 : 1,
          heightFactor: side.horizontal ? 1 : 0.4,
          child: ColoredBox(
            color: enabled
                ? AleraTokens.foreground
                : AleraTokens.foregroundFaint,
          ),
        ),
      ),
    ),
  );
}
