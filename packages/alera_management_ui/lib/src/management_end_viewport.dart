import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

/// A scroll view that may hang at its lower edge with [anchor], where the
/// framework reveals a row in the wrong place.
class ManagementChatScrollView extends CustomScrollView {
  const ManagementChatScrollView({
    super.key,
    super.controller,
    super.physics,
    super.keyboardDismissBehavior,
    super.anchor,
    super.center,
    super.slivers,
  });

  @override
  Widget buildViewport(
    BuildContext context,
    ViewportOffset offset,
    AxisDirection axisDirection,
    List<Widget> slivers,
  ) => _EndViewport(
    axisDirection: axisDirection,
    offset: offset,
    center: center,
    anchor: anchor,
    clipBehavior: clipBehavior,
    slivers: slivers,
  );
}

class _EndViewport extends Viewport {
  _EndViewport({
    super.axisDirection,
    super.anchor,
    required super.offset,
    super.center,
    super.clipBehavior,
    super.slivers,
  });

  @override
  RenderViewport createRenderObject(BuildContext context) => _RenderEndViewport(
    axisDirection: axisDirection,
    crossAxisDirection:
        crossAxisDirection ??
        Viewport.getDefaultCrossAxisDirection(context, axisDirection),
    anchor: anchor,
    offset: offset,
    clipBehavior: clipBehavior,
  );
}

class _RenderEndViewport extends RenderViewport {
  _RenderEndViewport({
    super.axisDirection,
    required super.crossAxisDirection,
    super.anchor,
    required super.offset,
    super.clipBehavior,
  });

  /// The framework counts from the upper edge, whatever [anchor] is.
  @override
  RevealedOffset getOffsetToReveal(
    RenderObject target,
    double alignment, {
    Rect? rect,
    Axis? axis,
  }) {
    final found = super.getOffsetToReveal(
      target,
      alignment,
      rect: rect,
      axis: axis,
    );
    final missing = size.height * anchor;
    return RevealedOffset(
      offset: found.offset + missing,
      rect: found.rect.translate(0, -missing),
    );
  }
}
