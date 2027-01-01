import 'package:flutter/material.dart';

import 'management_colors.dart';

/// The heading of an own message on a phone: who and when, what became of it
/// and what can be done, in one row. What does not fit moves to the next row.
class ManagementRoomStatusHeading extends StatelessWidget {
  const ManagementRoomStatusHeading({
    super.key,
    required this.who,
    required this.became,
    required this.tools,
  });
  final List<Widget> who;
  final List<Widget> became;
  final List<Widget> tools;

  // No `spacing` here: a Wrap leaves it out of its intrinsic width, and a card
  // of the user is only as wide as that.
  @override
  Widget build(BuildContext context) => ConstrainedBox(
    constraints: ManagementEntryKind.heading(true),
    child: Wrap(
      alignment: WrapAlignment.spaceBetween,
      runAlignment: WrapAlignment.center,
      crossAxisAlignment: WrapCrossAlignment.center,
      children: [
        Wrap(
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            Padding(
              padding: const EdgeInsets.only(right: 8),
              child: Row(mainAxisSize: MainAxisSize.min, children: who),
            ),
            ...became,
          ],
        ),
        // Apart from "Take Back", which nobody should press by mistake.
        if (tools.isNotEmpty)
          Padding(
            padding: const EdgeInsets.only(left: 8),
            child: Row(mainAxisSize: MainAxisSize.min, children: tools),
          ),
      ],
    ),
  );
}
