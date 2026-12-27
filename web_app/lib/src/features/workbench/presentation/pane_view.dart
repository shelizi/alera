import 'dart:math';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/domain/pane_layout.dart';
import 'package:alera_web/src/features/workbench/presentation/resize_handle.dart';
import 'package:alera_web/src/features/workbench/presentation/workbench_tab_chip.dart';
import 'package:flutter/material.dart';

/// Draws the panes of a [PaneLayout] with lines between them to drag.
class const PaneView({
  super.key,
  required final PaneLayout layout,
  required final Widget Function(PaneLeaf leaf) builder,
  required final ValueChanged<int> onFocus,
  required final void Function(int split, double fraction) onResize,

  /// A tab was dropped on a pane, or beside it when a side is given.
  required final void Function(WorkbenchTab tab, int pane, PaneSide? side)
  onDrop,

  /// How many tabs a pane has.
  required final int Function(int pane) count,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => _node(layout.root);

  Widget _node(PaneNode node) => switch (node) {
    PaneLeaf() => _leaf(node),
    PaneSplit() => LayoutBuilder(
      builder: (context, box) {
        const handle = AleraWebTokens.resizeHandleWidth;
        final horizontal = node.horizontal;
        final space = (horizontal ? box.maxWidth : box.maxHeight) - handle;
        final first = space * node.fraction;
        return Flex(
          direction: horizontal ? .horizontal : .vertical,
          crossAxisAlignment: .stretch,
          children: [
            SizedBox(
              width: horizontal ? first : null,
              height: horizontal ? null : first,
              child: _node(node.first),
            ),
            ResizeHandle(
              vertical: horizontal,
              onDrag: (moved) =>
                  onResize(node.id, node.fraction + moved / space),
              onDone: () {},
            ),
            Expanded(child: _node(node.second)),
          ],
        );
      },
    ),
  };

  Widget _leaf(PaneLeaf leaf) => Listener(
    onPointerDown: (_) => onFocus(leaf.id),
    child: DecoratedBox(
      position: .foreground,
      decoration: BoxDecoration(
        border: layout.isSplit && leaf.id == layout.focused
            ? .all(color: AleraTokens.border)
            : null,
      ),
      child: _DropArea(
        place: (tab, side) {
          final from = layout.paneOf(tab.item);
          final alone = count(from) < 2;
          // Its own pane has nothing to give up, or no room for another one.
          return from == leaf.id && (alone || side == null) ||
                  side != null && !alone && !layout.canSplit
              ? null
              : (side,);
        },
        onDrop: (tab, side) => onDrop(tab, leaf.id, side),
        child: builder(leaf),
      ),
    ),
  );
}

/// Shows where a dragged tab would go while it is over a pane.
class const _DropArea({
  /// Null when dropping the tab there would do nothing.
  required final (PaneSide?,)? Function(WorkbenchTab tab, PaneSide? side) place,
  required final void Function(WorkbenchTab tab, PaneSide? side) onDrop,
  required final Widget child,
}) extends StatefulWidget {
  @override
  State<_DropArea> createState() => _DropAreaState();
}

class _DropAreaState extends State<_DropArea> {
  (PaneSide?,)? _aim;

  (PaneSide?,)? _aimOf(DragTargetDetails<WorkbenchTab> drag) {
    final box = context.findRenderObject()! as RenderBox;
    return widget.place(
      drag.data,
      paneSideAt(box.globalToLocal(drag.offset), box.size),
    );
  }

  void _show((PaneSide?,)? aim) {
    if (aim != _aim) setState(() => _aim = aim);
  }

  @override
  Widget build(BuildContext context) => DragTarget<WorkbenchTab>(
    onMove: (drag) => _show(_aimOf(drag)),
    onLeave: (_) => _show(null),
    onAcceptWithDetails: (drag) {
      final aim = _aimOf(drag);
      _show(null);
      if (aim case (final side,)) widget.onDrop(drag.data, side);
    },
    builder: (context, _, _) => Stack(
      fit: .expand,
      children: [
        widget.child,
        if (_aim case (final side,))
          IgnorePointer(
            child: LayoutBuilder(
              builder: (_, box) {
                final size = box.biggest;
                final center = _center(size);
                return Align(
                  alignment: switch (side) {
                    .left => .centerLeft,
                    .right => .centerRight,
                    .up => .topCenter,
                    .down => .bottomCenter,
                    null => .center,
                  },
                  child: Container(
                    width: side == null
                        ? center.width
                        : side.horizontal
                        ? size.width / 2
                        : size.width,
                    height: side == null
                        ? center.height
                        : side.horizontal
                        ? size.height
                        : size.height / 2,
                    decoration: BoxDecoration(
                      color: AleraTokens.accentSubtle,
                      border: .all(color: AleraTokens.accent),
                      borderRadius: .circular(AleraTokens.radiusMd),
                    ),
                  ),
                );
              },
            ),
          ),
      ],
    ),
  );
}

/// The middle of a pane, where a tab joins it instead of splitting it.
Rect _center(Size pane) {
  const share = 0.36;
  const least = 96.0;
  return Rect.fromCenter(
    center: pane.center(.zero),
    width: min(pane.width, max(least, pane.width * share)),
    height: min(pane.height, max(least, pane.height * share)),
  );
}

/// The side of the middle a point is at, or null in the middle.
PaneSide? paneSideAt(Offset point, Size pane) {
  final center = _center(pane);
  if (center.contains(point)) return null;
  final across = max(center.left - point.dx, point.dx - center.right);
  final along = max(center.top - point.dy, point.dy - center.bottom);
  return max(0.0, across) >= max(0.0, along)
      ? (point.dx < pane.width / 2 ? .left : .right)
      : (point.dy < pane.height / 2 ? .up : .down);
}
