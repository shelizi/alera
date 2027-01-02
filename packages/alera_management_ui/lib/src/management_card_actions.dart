import 'package:flutter/material.dart';

/// The buttons of a card of an Agent: one row, one order and one height. The
/// row only wraps when the buttons do not fit.
class ManagementCardActions extends StatelessWidget {
  const ManagementCardActions({
    super.key,
    required this.touch,
    this.primary = const [],
    this.open,
    this.review = const [],
    this.others = const [],
  });

  final bool touch;

  /// What the card waits for, which is pressed first.
  final List<Widget> primary;

  /// The way to the Terminal of the Agent.
  final Widget? open;

  /// The changes and the graph of its worktree.
  final List<Widget> review;
  final List<Widget> others;

  static double heightFor(bool touch) => touch ? 44 : 32;

  @override
  Widget build(BuildContext context) => Wrap(
    crossAxisAlignment: WrapCrossAlignment.center,
    spacing: 6,
    runSpacing: 6,
    children: [
      for (final button in [...primary, ?open, ...review, ...others])
        SizedBox(height: heightFor(touch), child: button),
    ],
  );
}
