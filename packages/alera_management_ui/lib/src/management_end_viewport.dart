import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

import 'management_transcript_pivot.dart';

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
    this.placement,
  });

  /// What the scroll handle chose, measured in a row and not in pixels.
  final ManagementPlacement? placement;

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
    placement: placement,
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
    this.placement,
  });
  final bool Function()? holding;
  final double Function()? covered;
  final ManagementPlacement? placement;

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
    placement: placement,
  );

  @override
  void updateRenderObject(BuildContext context, RenderViewport renderObject) {
    super.updateRenderObject(context, renderObject);
    (renderObject as _RenderEndViewport)
      ..holding = holding
      ..covered = covered
      ..placement = placement;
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
    ManagementPlacement? placement,
  }) : _placement = placement;
  ManagementPlacement? _placement;
  int? _placed;

  set placement(ManagementPlacement? value) {
    if (_placement == value) return;
    _placement = value;
    markNeedsLayout();
  }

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
    final place = _placement;
    if (place == null || place.serial == _placed) {
      super.performLayout();
      return;
    }
    _placed = place.serial;
    // From the row itself, which is then built and has its real height. All of
    // it is one layout, so nothing shows in between.
    _moveTo(0);
    super.performLayout();
    // Rows that are built now may tell the end more exactly.
    for (var pass = 0; pass < 3 && _moveTo(_target(place)); pass++) {
      super.performLayout();
    }
  }

  bool _moveTo(double pixels) {
    final by = pixels - (offset as ScrollPosition).pixels;
    if (by.abs() <= precisionErrorTolerance) return false;
    offset.correctBy(by);
    return true;
  }

  double _target(ManagementPlacement place) {
    RenderObject? part = center;
    while (part is RenderSliverPadding) {
      part = part.child;
    }
    final row = part is RenderSliverMultiBoxAdaptor ? part.firstChild : null;
    final height = row == null ? 0.0 : row.size.height;
    final wanted = place.within * (height + place.lead) - place.lead;
    // Never further than where the last row stands at the lower edge.
    final end = center!.geometry!.scrollExtent - size.height;
    return wanted < end ? wanted : end;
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
