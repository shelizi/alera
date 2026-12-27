import 'dart:async';

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

import 'management_follow_scroll.dart';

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

  /// A saved place is about to be shown again.
  bool restoring = false;
  bool userScrolling = false;

  /// Counts what the reader did, so a late jump does not take them away.
  int _interaction = 0;
  int _search = 0;

  void dispose() {
    controller
      ..removeListener(remember)
      ..dispose();
    railCurrent.dispose();
    showsJump.dispose();
  }

  // During a layout/session transition the old and new ListViews can briefly
  // coexist. Never access ScrollController.position unless exactly one
  // laid-out viewport is attached.
  ScrollPosition? get position {
    if (controller.positions.length != 1) return null;
    final pos = controller.positions.single;
    return pos.hasPixels && pos.hasContentDimensions ? pos : null;
  }

  bool get following => !restoring && followsEnd();

  void setFollowing(bool value) {
    saveFollowsEnd(value);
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

  void jumpToLatest() {
    restoring = false;
    setFollowing(true);
    final pos = position;
    if (pos != null) pos.jumpTo(pos.maxScrollExtent);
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

  /// Folding something can bring the end back to a reader who had left it.
  /// Scrolling cannot tell, because nothing scrolled.
  void metricsChanged(ScrollMetrics metrics) {
    if (restoring) return;
    if (!userScrolling &&
        metrics.extentAfter <= ManagementFollowPhysics.rearmDistance) {
      setFollowing(true);
    } else {
      updateJump();
    }
  }

  /// Whether the reader moves by themselves.
  bool scrolled(ScrollNotification notification) {
    if (notification is UserScrollNotification) {
      userScrolling = notification.direction != ScrollDirection.idle;
    } else if (notification is ScrollEndNotification) {
      userScrolling = false;
      remember();
    }
    if (notification is ScrollUpdateNotification && !restoring) {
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
      restoring = false;
      return userScrolling = true;
    }
    return false;
  }
}
