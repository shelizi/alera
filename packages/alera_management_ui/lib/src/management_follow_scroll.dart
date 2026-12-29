import 'package:flutter/widgets.dart';

/// Keeps the newest message in place while the transcript grows, within the
/// same layout, so streamed text never shows one frame below the view.
class ManagementFollowPhysics extends ScrollPhysics {
  const ManagementFollowPhysics(this.following, {super.parent});
  final bool Function() following;

  /// Room for rounding. A reader who moved up one line is not following.
  static const rearmDistance = 4.0;

  /// The jump button stays away while the end is practically visible.
  static const jumpDistance = 48.0;

  @override
  ManagementFollowPhysics applyTo(ScrollPhysics? ancestor) =>
      ManagementFollowPhysics(following, parent: buildParent(ancestor));

  @override
  double adjustPositionForNewDimensions({
    required ScrollMetrics oldPosition,
    required ScrollMetrics newPosition,
    required bool isScrolling,
    required double velocity,
  }) => following()
      ? newPosition.maxScrollExtent
      : super.adjustPositionForNewDimensions(
          oldPosition: oldPosition,
          newPosition: newPosition,
          isScrolling: isScrolling,
          velocity: velocity,
        );
}

/// Whether the reader still follows the end after a scroll update. A view that
/// goes back to the end because something became shorter does not begin it.
bool managementFollowsAfterScroll({
  required bool following,
  required double delta,
  required double extentAfter,
}) {
  if (extentAfter <= ManagementFollowPhysics.rearmDistance) {
    return following || delta > 0;
  }
  return delta < 0 ? false : following;
}
