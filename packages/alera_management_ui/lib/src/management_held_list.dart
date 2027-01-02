import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

/// Keeps the topmost line on screen where it is while rows change their height,
/// within the same layout, so nothing jumps for one frame.
class ManagementHeldList extends SliverList {
  const ManagementHeldList({
    super.key,
    required this.holding,
    required super.delegate,
  });

  /// False while the end is followed instead.
  final bool Function() holding;

  @override
  RenderSliverList createRenderObject(BuildContext context) => _RenderHeldList(
    childManager: context as SliverMultiBoxAdaptorElement,
    holding: holding,
  );

  @override
  void updateRenderObject(BuildContext context, RenderObject renderObject) =>
      (renderObject as _RenderHeldList).holding = holding;
}

/// Returns the main-axis extent captured during the last layout pass of a
/// [ManagementHeldList] render sliver, avoiding cross-boundary `size` reads.
double managementFirstRowExtent(RenderObject? sliver) =>
    sliver is _RenderHeldList ? sliver.firstChildExtent : 0.0;

class _RenderHeldList extends RenderSliverList {
  _RenderHeldList({required super.childManager, required this.holding});
  bool Function() holding;
  double firstChildExtent = 0;

  /// The row that is held, and where its upper edge was.
  RenderBox? _row;
  double _edge = 0;

  /// The text of the row that is read, and how far below its upper edge. A row
  /// may change above it, such as when a picture there arrives.
  RenderBox? _text;
  double _within = 0;

  /// What it says, and what the text after it says. When paragraphs are added
  /// above, the same object gets the words of another one.
  String _words = '';
  String? _next;

  /// Rows before the center of the view grow upwards.
  bool get _upwards => constraints.growthDirection == GrowthDirection.reverse;

  /// Whether the reader is in this list. The one above or below the center of
  /// the view must not move the rows for its own sake then.
  bool get _reads {
    final height = constraints.viewportMainAxisExtent;
    final rest = constraints.remainingPaintExtent;
    return _upwards ? rest > height / 3 : height - rest <= height / 3;
  }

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
    // At its start another offset of the view changes nothing for the list,
    // so the view would ask for the same correction again and again. The rows
    // have their right places now.
    for (
      var again = 0;
      again < 3 &&
          constraints.scrollOffset == 0 &&
          geometry!.scrollOffsetCorrection != null;
      again++
    ) {
      super.performLayout();
    }
    firstChildExtent = firstChild == null ? 0 : paintExtentOf(firstChild!);
    if (geometry!.scrollOffsetCorrection case final own?) {
      // The list moves all of its rows by this much in the next pass.
      _edge += own;
      return;
    }
    var moved = 0.0;
    if (_reads && holding()) {
      if (_row case final row? when _built.contains(row)) {
        final edge = _upperEdge(row);
        final within = _placeIn(row) ?? _within;
        final sunk = within - _within;
        moved = edge - _edge + (_upwards ? -sunk : sunk);
        _edge = edge;
        _within = within;
      }
    }
    if (moved.abs() > precisionErrorTolerance) {
      geometry = SliverGeometry(scrollOffsetCorrection: moved);
      return;
    }
    _choose();
  }

  /// How far the text that is read is below the upper edge of [row] now.
  double? _placeIn(RenderBox row) {
    if (_text == null) return null;
    final texts = <RenderBox>[];
    void collect(RenderObject part) {
      if (part is RenderParagraph || part is RenderEditable) {
        texts.add(part as RenderBox);
      } else {
        part.visitChildrenForSemantics(collect);
      }
    }

    if (_part(_text, row) && _says(_text!).startsWith(_words)) {
      return _text!.localToGlobal(.zero, ancestor: row).dy;
    }
    collect(row);
    double? found;
    var sure = false;
    for (final (at, text) in texts.indexed) {
      if (_says(text) != _words) continue;
      final top = text.localToGlobal(.zero, ancestor: row).dy;
      final next = at + 1 < texts.length ? _says(texts[at + 1]) : null;
      final surer = next == _next;
      if (found == null ||
          surer && !sure ||
          surer == sure && (top - _within).abs() < (found - _within).abs()) {
        (found, sure) = (top, surer);
      }
    }
    if (found != null) return found;
    return _part(_text, row)
        ? _text!.localToGlobal(.zero, ancestor: row).dy
        : null;
  }

  static bool _part(RenderObject? part, RenderBox row) {
    while (part != null && part != row) {
      part = part.parent;
    }
    return part != null;
  }

  static String _says(RenderBox text) => switch (text) {
    RenderParagraph(:final text) => text.toPlainText(),
    RenderEditable(:final plainText) => plainText,
    _ => '',
  };

  @override
  void paint(PaintingContext context, Offset offset) {
    super.paint(context, offset);
    _text = null;
    _within = 0;
    final row = _row;
    if (row == null || childScrollOffset(row) == null) return;
    final edge = _upperEdge(row);
    final near = constraints.scrollOffset;
    final hidden = _upwards
        ? edge - near - constraints.remainingPaintExtent
        : near - edge;
    _next = null;
    void look(RenderObject part) {
      if (_next != null) return;
      if (part is RenderParagraph || part is RenderEditable) {
        final text = part as RenderBox;
        if (_text != null) {
          _next = _says(text);
          return;
        }
        final top = text.localToGlobal(.zero, ancestor: row).dy;
        if (top + text.size.height <= hidden + 1) return;
        _text = text;
        _within = top;
        _words = _says(text);
      } else {
        part.visitChildrenForSemantics(look);
      }
    }

    if (hidden > 0) look(row);
  }

  void _choose() {
    final before = _row;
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
    if (_row != before) {
      _text = null;
      _within = 0;
    }
  }
}
