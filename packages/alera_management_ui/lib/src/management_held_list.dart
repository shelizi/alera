import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

/// Keeps the topmost row on screen where it is while rows change their height,
/// within the same layout, so nothing jumps for one frame.
class ManagementHeldList extends SliverList {
  const ManagementHeldList({
    super.key,
    required this.holding,
    this.hangsAtEnd = false,
    this.covered,
    required super.delegate,
  });

  /// False while the end is followed instead.
  final bool Function() holding;

  /// Whether the rows move with the lower edge when the view gets another
  /// height. Set for one of the slivers only, because it moves all of them.
  final bool hangsAtEnd;

  /// How much a touch keyboard takes from the height. Above it the newest
  /// message in view matters, so the rows move up with it.
  final double Function()? covered;

  @override
  RenderSliverList createRenderObject(BuildContext context) => _RenderHeldList(
    childManager: context as SliverMultiBoxAdaptorElement,
    holding: holding,
    hangsAtEnd: hangsAtEnd,
    covered: covered,
  );

  @override
  void updateRenderObject(BuildContext context, RenderObject renderObject) =>
      (renderObject as _RenderHeldList)
        ..holding = holding
        ..hangsAtEnd = hangsAtEnd
        ..covered = covered;
}

class _RenderHeldList extends RenderSliverList {
  _RenderHeldList({
    required super.childManager,
    required this.holding,
    required this.hangsAtEnd,
    required this.covered,
  });
  bool Function() holding;
  bool hangsAtEnd;
  double Function()? covered;

  /// The row that is held, and where its upper edge was.
  RenderBox? _row;
  double _edge = 0;
  double? _height;

  /// Rows before the center of the view grow upwards.
  bool get _upwards => constraints.growthDirection == GrowthDirection.reverse;

  double _upperEdge(RenderBox row) {
    final start = childScrollOffset(row)!;
    return _upwards ? start + row.size.height : start;
  }

  Iterable<RenderBox> get _built sync* {
    for (var row = firstChild; row != null; row = childAfter(row)) {
      if (childScrollOffset(row) != null) yield row;
    }
  }

  @override
  void performLayout() {
    super.performLayout();
    if (geometry!.scrollOffsetCorrection case final own?) {
      // The list moves all of its rows by this much in the next pass.
      _edge += own;
      return;
    }
    final height = constraints.viewportMainAxisExtent + (covered?.call() ?? 0);
    var moved = 0.0;
    if (holding()) {
      if (_row case final row? when _built.contains(row)) {
        final edge = _upperEdge(row);
        moved = edge - _edge;
        _edge = edge;
      }
      if (hangsAtEnd) {
        final grown = height - (_height ?? height);
        moved += _upwards ? -grown : grown;
      }
    }
    _height = height;
    if (moved.abs() > precisionErrorTolerance) {
      geometry = SliverGeometry(scrollOffsetCorrection: moved);
      return;
    }
    _choose();
  }

  void _choose() {
    _row = null;
    final near = constraints.scrollOffset;
    final far = near + constraints.remainingPaintExtent;
    final shown = [
      for (final row in _built)
        if (childScrollOffset(row)! < far &&
            childScrollOffset(row)! + row.size.height > near)
          row,
    ];
    for (final row in _upwards ? shown.reversed : shown) {
      final edge = _upperEdge(row);
      _row ??= row;
      // The last line of a row is not what is being read. The one below is.
      final cut = _upwards ? edge - far : near - edge;
      if (cut <= 0 ||
          row.size.height - cut >= constraints.viewportMainAxisExtent / 3) {
        _row = row;
        break;
      }
    }
    if (_row case final row?) _edge = _upperEdge(row);
  }
}
