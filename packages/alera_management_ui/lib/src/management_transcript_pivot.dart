import 'package:flutter/widgets.dart';

/// Where the rows are split while the scroll handle decides what shows: before
/// the row [offset] places after the row [key], of which the part [within] lies
/// above the upper edge. [serial] counts the placements, so that each one is
/// applied once and the reader can scroll on from it.
typedef ManagementTranscriptPivot = ({
  String key,
  int offset,
  double within,
  int serial,
});

/// A place for the viewport to take up: the part [within] of the first row
/// below its center above the upper edge. [lead] is room that belongs to that
/// row, above it.
typedef ManagementPlacement = ({double within, double lead, int serial});

/// The rows of both directions, split again before the row [at].
({SliverChildBuilderDelegate older, SliverChildBuilderDelegate newer})
managementSplitRows(
  SliverChildBuilderDelegate older,
  SliverChildBuilderDelegate newer,
  int at,
) {
  final above = older.childCount!;
  final count = above + newer.childCount!;
  Widget? row(BuildContext context, int index) => index < above
      ? older.builder(context, above - 1 - index)
      : newer.builder(context, index - above);
  int? find(Key key) {
    if (older.findChildIndexCallback?.call(key) case final found?) {
      return above - 1 - found;
    }
    if (newer.findChildIndexCallback?.call(key) case final found?) {
      return above + found;
    }
    return null;
  }

  return (
    older: SliverChildBuilderDelegate(
      (context, index) => row(context, at - 1 - index),
      childCount: at,
      findChildIndexCallback: (key) => switch (find(key)) {
        final found? when found < at => at - 1 - found,
        _ => null,
      },
    ),
    newer: SliverChildBuilderDelegate(
      (context, index) => row(context, at + index),
      childCount: count - at,
      findChildIndexCallback: (key) => switch (find(key)) {
        final found? when found >= at => found - at,
        _ => null,
      },
    ),
  );
}
