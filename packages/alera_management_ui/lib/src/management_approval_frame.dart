import 'package:flutter/material.dart';

import 'management_colors.dart';

/// Around a request that waits for the user: who asks, what for, and the
/// answers. The request scrolls, the answers always stay in sight.
class ManagementApprovalFrame extends StatelessWidget {
  const ManagementApprovalFrame({
    super.key,
    required this.heading,
    required this.request,
    required this.answers,
    this.trailing,
    this.scroll,
  });
  final Widget heading;

  /// Beside the heading.
  final Widget? trailing;
  final List<Widget> request;
  final List<Widget> answers;

  /// With one, a bar shows that there is more to read.
  final ScrollController? scroll;

  static ButtonStyle button(BuildContext context, {required bool touch}) =>
      ButtonStyle(
        minimumSize: WidgetStatePropertyAll(Size(0, touch ? 40 : 28)),
        padding: const WidgetStatePropertyAll(
          EdgeInsets.symmetric(horizontal: 10),
        ),
        tapTargetSize: MaterialTapTargetSize.shrinkWrap,
        textStyle: WidgetStatePropertyAll(
          Theme.of(context).textTheme.bodySmall
              ?.copyWith(fontWeight: FontWeight.w500),
        ),
        shape: WidgetStatePropertyAll(
          RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
        ),
      );

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    final read = SingleChildScrollView(
      primary: false,
      controller: scroll,
      padding: const EdgeInsets.only(left: 20, right: 4, bottom: 8),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: request,
      ),
    );
    return Container(
      padding: const EdgeInsets.fromLTRB(10, 6, 6, 10),
      decoration: BoxDecoration(
        color: colors.surfaceContainerHighest,
        borderRadius: BorderRadius.circular(10),
        border: Border.all(color: colors.outline),
      ),
      child: Material(
        type: MaterialType.transparency,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Row(
              children: [
                const Icon(
                  Icons.gpp_maybe_outlined,
                  size: 14,
                  color: ManagementColors.waiting,
                ),
                const SizedBox(width: 6),
                Expanded(child: heading),
                ?trailing,
              ],
            ),
            Flexible(
              child: scroll == null
                  ? read
                  : Scrollbar(
                      controller: scroll,
                      thumbVisibility: true,
                      child: read,
                    ),
            ),
            Padding(
              padding: const EdgeInsets.only(left: 20),
              child: Wrap(spacing: 6, runSpacing: 6, children: answers),
            ),
          ],
        ),
      ),
    );
  }
}
