import 'dart:async';

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

import 'management_follow_scroll.dart';
import 'management_transcript_pivot.dart';

/// Where the reader of a chat is: at the end, which is followed, or further
/// up, which is kept. It knows rows only by their keys.
class ManagementTranscriptScroll {
  ManagementTranscriptScroll({
    required this.followsEnd,
    required this.saveFollowsEnd,
    required this.saveOffset,
    required this.railKeyOf,
  }) {
    controller.addListener(remember);
  }

  final bool Function() followsEnd;
  final ValueChanged<bool> saveFollowsEnd;
  final ValueChanged<double> saveOffset;

  /// The mark of the rail that belongs to a row, by its place in [rowKeys].
  final String? Function(int row) railKeyOf;

  final controller = ScrollController();

  /// Built rows, by the key each one has in [rowKeys].
  final anchors = <String, BuildContext>{};
  List<String> rowKeys = const [];
  final railCurrent = ValueNotifier<String?>(null);
  final showsJump = ValueNotifier(false);

  /// How the rows are split while the handle decides what shows.
  final pivot = ValueNotifier<ManagementTranscriptPivot?>(null);

  /// How far down the handle is while it is held.
  final handle = ValueNotifier<double?>(null);
  bool dragging = false;
  int _placements = 0;

  /// A saved place is about to be shown again.
  bool restoring = false;
  bool userScrolling = false;

  /// Someone was led to a row. Nothing leads away from it, not even the end
  /// coming into view, before they scroll themselves.
  bool stays = false;

  /// Counts what the reader did, so a late jump does not take them away.
  int _interaction = 0;
  int _search = 0;

  void dispose() {
    controller
      ..removeListener(remember)
      ..dispose();
    railCurrent.dispose();
    showsJump.dispose();
    pivot.dispose();
    handle.dispose();
  }

  // During a layout/session transition the old and new ListViews can briefly
  // coexist. Never access ScrollController.position unless exactly one
  // laid-out viewport is attached.
  ScrollPosition? get position {
    if (controller.positions.length != 1) return null;
    final pos = controller.positions.single;
    return pos.hasPixels && pos.hasContentDimensions ? pos : null;
  }

  bool get following => !restoring && !dragging && followsEnd();

  void setFollowing(bool value) {
    saveFollowsEnd(value && !stays);
    updateJump();
  }

  bool get atEnd =>
      (position?.extentAfter ?? 0) <= ManagementFollowPhysics.rearmDistance;

  void remember() {
    // A session transition can still expose the departing viewport. Do not
    // replace the destination's saved offset until its own restore completes.
    if (restoring) return;
    if (position case final pos?) saveOffset(pos.pixels);
  }

  void updateJump() {
    _trackRail();
    final pos = position;
    showsJump.value =
        pos != null &&
        !restoring &&
        !following &&
        pos.extentAfter > ManagementFollowPhysics.jumpDistance;
  }

  /// Which row is at the upper edge, counted with those before it, and how
  /// much of it lies above: 2.5 is the middle of the third row. [top] is the
  /// room above the first row, which belongs to it.
  double rowAtHandle(int count, int leading, double top) {
    final (pos, viewport) = (position, _viewport);
    if (pos == null || viewport == null) return count.toDouble();
    if (pos.extentBefore <= 0.5) return 0;
    var after = 0.0;
    for (final (index, key) in rowKeys.indexed) {
      final box = _itemBox(key);
      if (box == null) continue;
      final row = index + leading;
      final lead = row == 0 ? top : 0.0;
      final edge = box.localToGlobal(Offset.zero, ancestor: viewport).dy - lead;
      final height = box.size.height + lead;
      // Rows without a key, such as the button for older ones, lie above.
      if (edge > 0.01) {
        return index == 0
            ? row * pos.extentBefore / (pos.extentBefore + edge)
            : row.toDouble();
      }
      if (edge + height > 0.01) {
        return row + (-edge / height).clamp(0.0, 1.0);
      }
      after = row + 1.0;
    }
    return after.clamp(0, count.toDouble());
  }

  /// The row of the list that holds [key], with the space that belongs to it.
  RenderBox? _itemBox(String key) {
    RenderObject? part = _box(key);
    while (part != null &&
        part.parentData is! SliverMultiBoxAdaptorParentData) {
      part = part.parent;
    }
    return part is RenderBox ? part : null;
  }

  /// Whether the last row ends in view.
  bool get showsEnd {
    if (atEnd) return true;
    final height = _viewport?.size.height;
    if (height == null || rowKeys.isEmpty) return false;
    final bottom = _bottomOf(rowKeys.last);
    return bottom != null && bottom <= height + 0.5;
  }

  void startDrag() {
    _interaction++;
    stopShowing();
    restoring = stays = false;
    dragging = true;
    setFollowing(false);
  }

  /// Shows the rows from [place] on, as [rowAtHandle] counts them, of the
  /// [count] there were with [keys].
  void showRow(
    double place,
    List<String> keys, {
    required int count,
    required int leading,
  }) {
    final row = place.floor().clamp(0, count);
    final known = (row - leading).clamp(0, keys.length - 1);
    pivot.value = (
      key: keys[known],
      offset: row - leading - known,
      within: row == count ? 0 : place - row,
      serial: ++_placements,
    );
  }

  void endDrag({required bool atEnd}) {
    dragging = false;
    handle.value = null;
    if (atEnd) {
      jumpToLatest();
      return;
    }
    setFollowing(false);
    // The last placement may still wait for its layout.
    WidgetsBinding.instance
      ..addPostFrameCallback((_) {
        if (dragging) return;
        remember();
        updateJump();
      })
      ..ensureVisualUpdate();
  }

  /// Moves by the height of the view, as the reader's own scroll.
  void page(int direction) {
    final pos = position;
    if (pos == null) return;
    _interaction++;
    stopShowing();
    restoring = stays = false;
    pos.jumpTo(
      (pos.pixels + direction * pos.viewportDimension).clamp(
        pos.minScrollExtent,
        pos.maxScrollExtent,
      ),
    );
  }

  void jumpToLatest() {
    final split = pivot.value != null;
    pivot.value = null;
    restoring = stays = false;
    setFollowing(true);
    final pos = position;
    if (pos != null) pos.jumpTo(pos.maxScrollExtent);
    // The end is counted anew once the rows are split as before.
    if (split) scrollToLatest(() => following);
  }

  /// After the next frame, unless the reader moves or [still] is false.
  void scrollToLatest(bool Function() still) {
    final interaction = _interaction;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!still() || restoring || interaction != _interaction) return;
      final pos = position;
      if (pos != null) pos.jumpTo(pos.maxScrollExtent);
    });
  }

  /// Shows [offset] again, or the end without one, once [ready].
  void restore(double? offset, {required bool Function() ready}) {
    pivot.value = null;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!ready() || !restoring) return;
      final pos = position;
      if (pos == null) return;
      pos.jumpTo(
        (offset ?? pos.maxScrollExtent)
            .clamp(pos.minScrollExtent, pos.maxScrollExtent)
            .toDouble(),
      );
      restoring = false;
      remember();
      updateJump();
    });
  }

  /// Shows the row [id] so that it ends [bottom] below the upper edge, or as
  /// a whole at the top without one. An infinite [bottom] is [below] above the
  /// lower edge. A row that is not built yet is looked for at [start], or where
  /// the rows below it hang at the lower edge.
  void placeAt(
    String id,
    double? bottom, {
    double below = 0,
    double? start,
    required bool Function() still,
    required VoidCallback onThere,
  }) {
    final interaction = ++_interaction;
    _search++;
    restoring = true;
    // A place saved for another chat counts from its own rows.
    if (start != null) pivot.value = null;
    void step(int left) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!still()) return;
        if (!restoring || interaction != _interaction) return onThere();
        if (position case final pos?) {
          final now = _bottomOf(id);
          final wanted = bottom == double.infinity
              ? pos.viewportDimension - below
              : bottom ?? (_box(id)?.size.height ?? 0) + 12;
          pos.jumpTo(
            (now == null
                    ? start ?? pos.viewportDimension - wanted
                    : pos.pixels + now - wanted)
                .clamp(pos.minScrollExtent, pos.maxScrollExtent),
          );
        }
        // How far one can scroll is only known once the rows are built.
        if (left > 0) return step(left - 1);
        restoring = false;
        onThere();
      });
      WidgetsBinding.instance.scheduleFrame();
    }

    step(3);
  }

  /// Whether the row is built, so that its place is known.
  bool knows(String id) => _box(id) != null;

  RenderBox? get _viewport {
    final box = position?.context.notificationContext?.findRenderObject();
    return box is RenderBox && box.attached ? box : null;
  }

  double? _bottomOf(String key) {
    final (box, viewport) = (_box(key), _viewport);
    if (box == null || viewport == null) return null;
    return box.localToGlobal(Offset(0, box.size.height), ancestor: viewport).dy;
  }

  /// The rows that show below the upper edge, the uppermost first.
  Iterable<String> get rowsInView => rowKeys.where(
    (key) => (_bottomOf(key) ?? 0) > 24 && (_box(key)?.size.height ?? 0) > 0,
  );

  /// The uppermost row in view and how far below the upper edge it ends.
  ({String id, double bottom})? get topRow {
    for (final key in rowKeys) {
      final bottom = _bottomOf(key);
      if (bottom != null && bottom > 0) return (id: key, bottom: bottom);
    }
    return null;
  }

  /// The lowest row whose end is in view.
  String? get lowestRow {
    final height = _viewport?.size.height;
    if (height == null) return null;
    for (final key in rowKeys.reversed) {
      final bottom = _bottomOf(key);
      if (bottom != null && bottom <= height + 1) {
        return bottom > 0 ? key : null;
      }
    }
    return null;
  }

  /// Moves to the row at [target], which is asked again with every step. Rows
  /// are only measured on screen, so a far one is approached by what the
  /// visible ones suggest until it is there.
  void show(int Function() target, {VoidCallback? onThere}) {
    restoring = false;
    _interaction++;
    setFollowing(false);
    _approach(target, onThere, ++_search, 0, 0);
  }

  void stopShowing() => _search++;

  void _approach(
    int Function() target,
    VoidCallback? onThere,
    int search,
    int tries,
    double last,
  ) {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (search != _search) return;
      final row = target();
      final pos = position;
      if (row < 0 || row >= rowKeys.length || pos == null) return;
      if (_box(rowKeys[row]) case final box?) {
        // The start of what is taller than the view matters, not its middle.
        final tall = box.size.height > pos.viewportDimension * 0.8;
        unawaited(pos.ensureVisible(box, alignment: tall ? 0 : 0.15));
        onThere?.call();
        return;
      }
      final built = [
        for (final (index, key) in rowKeys.indexed)
          if (_box(key) != null) index,
      ];
      if (built.isEmpty || tries >= 60) return;
      final distance = row < built.first ? row - built.first : row - built.last;
      var step = distance * pos.viewportDimension / built.length;
      // Having gone past it, close in instead of swinging to and fro.
      if (last != 0 && step.sign != last.sign) {
        step = step.sign * (last.abs() / 2).clamp(20, step.abs());
      }
      pos.jumpTo(
        (pos.pixels + step).clamp(pos.minScrollExtent, pos.maxScrollExtent),
      );
      _approach(target, onThere, search, tries + 1, step);
    });
    WidgetsBinding.instance.scheduleFrame();
  }

  /// A row with a place in the list. One with the focus is kept without one.
  RenderBox? _box(String key) {
    final box = anchors[key]?.findRenderObject();
    if (box is! RenderBox || !box.attached || !box.hasSize) return null;
    for (RenderObject? part = box; part != null; part = part.parent) {
      if (part is RenderSliver) break;
      if (part.parentData case KeepAliveParentDataMixin(keptAlive: true)) {
        return null;
      }
      // Not placed yet, such as while the list looks for its first row.
      if (part.parentData case SliverMultiBoxAdaptorParentData(
        layoutOffset: null,
      )) {
        return null;
      }
    }
    return box;
  }

  /// Marks the message whose turn is at the top of the view.
  void _trackRail() {
    final pos = position;
    if (pos == null || rowKeys.isEmpty) return;
    final viewport = pos.context.notificationContext?.findRenderObject();
    if (viewport is! RenderBox || !viewport.attached) return;
    var row = rowKeys.length - 1;
    if (!atEnd) {
      for (final (index, key) in rowKeys.indexed) {
        final box = _box(key);
        if (box == null) continue;
        final bottom = box
            .localToGlobal(Offset(0, box.size.height), ancestor: viewport)
            .dy;
        if (bottom > 24) {
          row = index;
          break;
        }
      }
    }
    railCurrent.value = railKeyOf(row);
  }

  /// The end can come into view without anybody scrolling, such as when the
  /// keyboard closes or something is folded. Whoever had left it still reads,
  /// so nothing is followed before they scroll there. The button is not needed
  /// meanwhile.
  void metricsChanged() {
    if (!restoring) updateJump();
  }

  /// Whether the reader moves by themselves.
  bool scrolled(ScrollNotification notification) {
    if (notification is UserScrollNotification) {
      userScrolling = notification.direction != ScrollDirection.idle;
    } else if (notification is ScrollEndNotification) {
      userScrolling = false;
      remember();
    }
    if (notification is ScrollUpdateNotification && !restoring && !dragging) {
      setFollowing(
        managementFollowsAfterScroll(
          following: following,
          delta: notification.scrollDelta ?? 0,
          extentAfter: notification.metrics.extentAfter,
        ),
      );
    }
    if (notification is ScrollStartNotification &&
            notification.dragDetails != null ||
        notification is UserScrollNotification &&
            notification.direction != ScrollDirection.idle) {
      _interaction++;
      restoring = stays = false;
      return userScrolling = true;
    }
    return false;
  }
}
