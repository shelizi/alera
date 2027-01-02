import 'package:flutter/widgets.dart';

/// Where the rows are split while the scroll handle decides what shows: the row
/// [offset] places after the row [key] begins [anchor] of the height below the
/// upper edge. Rows that are only estimated never take part, and rows that come
/// in above or below move nothing.
typedef ManagementTranscriptPivot = ({String key, int offset, double anchor});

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
