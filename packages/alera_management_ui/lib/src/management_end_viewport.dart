import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

/// A scroll view that may hang at its lower edge with [anchor], where the
/// framework reveals a row in the wrong place.
class ManagementChatScrollView extends CustomScrollView {
  const ManagementChatScrollView({
    super.key,
    super.controller,
    super.physics,
    super.scrollBehavior,
    super.keyboardDismissBehavior,
    super.anchor,
    super.center,
    super.slivers,
    this.holding,
    this.covered,
  });

  /// Whether someone reads further up, whose rows keep their distance to the
  /// upper edge when the view gets another height.
  final bool Function()? holding;

  /// How much a touch keyboard takes from the height. Above it the newest
  /// message in view matters, so the rows move up with it.
  final double Function()? covered;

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
    holding: holding,
    covered: covered,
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
    this.holding,
    this.covered,
  });
  final bool Function()? holding;
  final double Function()? covered;

  @override
  RenderViewport createRenderObject(BuildContext context) => _RenderEndViewport(
    axisDirection: axisDirection,
    crossAxisDirection:
        crossAxisDirection ??
        Viewport.getDefaultCrossAxisDirection(context, axisDirection),
    anchor: anchor,
    offset: offset,
    clipBehavior: clipBehavior,
    holding: holding,
    covered: covered,
  );

  @override
  void updateRenderObject(BuildContext context, RenderViewport renderObject) {
    super.updateRenderObject(context, renderObject);
    (renderObject as _RenderEndViewport)
      ..holding = holding
      ..covered = covered;
  }
}

class _RenderEndViewport extends RenderViewport {
  _RenderEndViewport({
    super.axisDirection,
    required super.crossAxisDirection,
    super.anchor,
    required super.offset,
    super.clipBehavior,
    this.holding,
    this.covered,
  });
  bool Function()? holding;
  double Function()? covered;
  double? _height;

  /// Rows hang at the lower edge as far as [anchor] says, so they would move
  /// with it.
  @override
  void performLayout() {
    final height = size.height + (covered?.call() ?? 0);
    final grown = (height - (_height ?? height)) * anchor;
    _height = height;
    if (grown != 0 && (holding?.call() ?? false)) offset.correctBy(grown);
    super.performLayout();
  }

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
