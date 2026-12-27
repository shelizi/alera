import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/hover_builder.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// A row being dragged. It can only take the place of a row with the same
/// [siblings], because dragging changes the order and nothing else.
class const SidebarDrag({
  required final String id,
  required final Object siblings,
});

/// Gives [child] a handle to drag it by, and lets others be dropped on it.
class const SidebarReorderable({
  super.key,
  required final SidebarDrag item,
  required final String label,

  /// Called with the id of the row that takes the place of this one.
  required final ValueChanged<String> onDrop,
  required final Widget child,
}) extends StatelessWidget {
  static const _hint = 'Hold the handle for 0.5s to reorder';
  static const _handle = Size(24, 28);

  @override
  Widget build(BuildContext context) => DragTarget<SidebarDrag>(
    onWillAcceptWithDetails: (drag) =>
        drag.data.id != item.id && drag.data.siblings == item.siblings,
    onAcceptWithDetails: (drag) => onDrop(drag.data.id),
    builder: (context, dropping, _) => AnimatedContainer(
      duration: AleraTokens.durationFast,
      decoration: BoxDecoration(
        color: dropping.isEmpty ? Colors.transparent : AleraTokens.surface,
        border: Border(
          top: BorderSide(
            color: dropping.isEmpty
                ? Colors.transparent
                : AleraTokens.foreground,
            width: AleraTokens.strokeSm,
          ),
        ),
      ),
      child: Row(
        children: [
          Expanded(child: child),
          Tooltip(
            message: context.tr(_hint),
            // A long press on the handle has to start the drag instead.
            triggerMode: .tap,
            child: LongPressDraggable<SidebarDrag>(
              data: item,
              feedback: _feedback(context),
              childWhenDragging: SizedBox.fromSize(size: _handle),
              child: MouseRegion(
                cursor: SystemMouseCursors.grab,
                child: HoverBuilder(
                  builder: (context, hovered) => Container(
                    width: _handle.width,
                    height: _handle.height,
                    decoration: BoxDecoration(
                      color: hovered ? AleraTokens.surface : Colors.transparent,
                      borderRadius: .circular(AleraTokens.radiusMd),
                    ),
                    child: Icon(
                      LucideIcons.gripVertical,
                      size: AleraTokens.space16,
                      color: hovered
                          ? AleraTokens.foreground
                          : AleraTokens.foregroundFaint,
                    ),
                  ),
                ),
              ),
            ),
          ),
        ],
      ),
    ),
  );

  Widget _feedback(BuildContext context) => Material(
    color: AleraTokens.surface,
    elevation: AleraTokens.space6,
    borderRadius: .circular(AleraTokens.radiusLg),
    child: Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: AleraTokens.space12,
        vertical: AleraTokens.space8,
      ),
      child: Row(
        mainAxisSize: .min,
        spacing: AleraTokens.space8,
        children: [
          const Icon(LucideIcons.gripVertical, size: AleraWebTokens.iconMd),
          Text(label, style: Theme.of(context).textTheme.bodyMedium),
        ],
      ),
    ),
  );
}
