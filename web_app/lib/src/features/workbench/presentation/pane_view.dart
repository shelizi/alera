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
        canSplit: layout.canSplit,
        onDrop: (tab, side) => onDrop(tab, leaf.id, side),
        child: builder(leaf),
      ),
    ),
  );
}

/// Shows where a dragged tab would go while it is over a pane.
class const _DropArea({
  required final bool canSplit,
  required final void Function(WorkbenchTab tab, PaneSide? side) onDrop,
  required final Widget child,
}) extends StatefulWidget {
  @override
  State<_DropArea> createState() => _DropAreaState();
}

class _DropAreaState extends State<_DropArea> {
  Offset? _at;

  PaneSide? _sideAt(Offset position, Size size) => widget.canSplit
      ? paneSideAt(position.dx / size.width, position.dy / size.height)
      : null;

  @override
  Widget build(BuildContext context) => DragTarget<WorkbenchTab>(
    onMove: (drag) => setState(() {
      _at = (context.findRenderObject()! as RenderBox).globalToLocal(
        drag.offset,
      );
    }),
    onLeave: (_) => setState(() => _at = null),
    onAcceptWithDetails: (drag) {
      final box = context.findRenderObject()! as RenderBox;
      final side = _sideAt(box.globalToLocal(drag.offset), box.size);
      setState(() => _at = null);
      widget.onDrop(drag.data, side);
    },
    builder: (context, _, _) => Stack(
      fit: .expand,
      children: [
        widget.child,
        if (_at case final at?)
          IgnorePointer(
            child: LayoutBuilder(
              builder: (_, box) {
                final side = _sideAt(at, box.biggest);
                return FractionallySizedBox(
                  alignment: switch (side) {
                    .left => .centerLeft,
                    .right => .centerRight,
                    .up => .topCenter,
                    .down => .bottomCenter,
                    null => .center,
                  },
                  widthFactor: side?.horizontal ?? false ? 0.5 : 1,
                  heightFactor: side == null || side.horizontal ? 1 : 0.5,
                  child: const ColoredBox(color: AleraTokens.accentSubtle),
                );
              },
            ),
          ),
      ],
    ),
  );
}

/// The edge a point is near, given as shares of the pane, or null in the middle.
PaneSide? paneSideAt(double x, double y) {
  const edge = 0.25;
  final (distance, side) = [
    (x, PaneSide.left),
    (1 - x, PaneSide.right),
    (y, PaneSide.up),
    (1 - y, PaneSide.down),
  ].reduce((nearest, other) => other.$1 < nearest.$1 ? other : nearest);
  return distance < edge ? side : null;
}
