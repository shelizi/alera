import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/hover_builder.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:flutter/material.dart';

/// The line between two panes. Dragging it reports how far the mouse moved.
class const ResizeHandle({
  super.key,
  required final ValueChanged<double> onDrag,
  required final VoidCallback onDone,

  /// True for the line between a left and a right pane.
  final bool vertical = true,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => MouseRegion(
    cursor: vertical
        ? SystemMouseCursors.resizeColumn
        : SystemMouseCursors.resizeRow,
    child: GestureDetector(
      behavior: .opaque,
      onHorizontalDragUpdate: vertical ? (drag) => onDrag(drag.delta.dx) : null,
      onHorizontalDragEnd: vertical ? (_) => onDone() : null,
      onVerticalDragUpdate: vertical ? null : (drag) => onDrag(drag.delta.dy),
      onVerticalDragEnd: vertical ? null : (_) => onDone(),
      child: HoverBuilder(
        builder: (_, hovered) => Container(
          width: vertical ? AleraWebTokens.resizeHandleWidth : null,
          height: vertical ? null : AleraWebTokens.resizeHandleWidth,
          alignment: .center,
          child: Container(
            width: vertical ? 1 : null,
            height: vertical ? null : 1,
            color: hovered ? AleraTokens.accent : AleraTokens.borderSubtle,
          ),
        ),
      ),
    ),
  );
}
