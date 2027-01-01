import 'package:flutter/material.dart';

import 'management_colors.dart';
import 'management_localizations.dart';

/// The one thing a card waits for, so it stands out from its other buttons.
/// The primary color of Alera is a gray, which would not.
class ManagementMainButton extends StatelessWidget {
  const ManagementMainButton({
    super.key,
    required this.label,
    required this.icon,
    required this.color,
    required this.onPressed,
    this.touch = false,
  });

  /// Ends work of the user. [busy] is until the Host has answered.
  const ManagementMainButton.accept({
    super.key,
    required this.onPressed,
    this.touch = false,
    bool busy = false,
  }) : label = busy ? 'Marking as Done…' : 'Mark as Done',
       icon = Icons.check,
       color = ManagementColors.done;

  /// Asks the lead to check a report.
  const ManagementMainButton.askLead({
    super.key,
    required this.onPressed,
    this.touch = false,
    bool busy = false,
  }) : label = busy ? 'Asking the Lead…' : 'Ask the Lead to Check',
       icon = Icons.fact_check_outlined,
       color = ManagementColors.done;

  final String label;
  final IconData icon;
  final Color color;
  final VoidCallback? onPressed;
  final bool touch;

  @override
  Widget build(BuildContext context) => FilledButton.icon(
    style: FilledButton.styleFrom(
      backgroundColor: color,
      foregroundColor: ManagementColors.onBright,
      iconColor: ManagementColors.onBright,
      disabledBackgroundColor: color.withValues(alpha: 0.16),
      disabledForegroundColor: color.withValues(alpha: 0.7),
      disabledIconColor: color.withValues(alpha: 0.7),
      visualDensity: VisualDensity.standard,
      padding: EdgeInsets.symmetric(horizontal: touch ? 20 : 14),
      minimumSize: Size(touch ? 120 : 0, touch ? 44 : 32),
      tapTargetSize: MaterialTapTargetSize.shrinkWrap,
      textStyle: Theme.of(context).textTheme.labelLarge
          ?.copyWith(fontWeight: FontWeight.w600),
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
    ),
    onPressed: onPressed,
    icon: Icon(icon, size: touch ? 20 : 16),
    label: ManagementText(label),
  );
}

/// Why work was not marked as done or cannot be checked, on the card it is about.
class ManagementNotAccepted extends StatelessWidget {
  const ManagementNotAccepted(this.reason, {super.key});
  final String reason;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Text(
      managementText(context, reason),
      style: theme.textTheme.bodySmall?.copyWith(
        color: theme.colorScheme.error,
      ),
    );
  }
}

/// The way to the Terminal of a worker. It stands out from the other buttons of
/// a card without rivaling the one the card waits for.
class ManagementOpenAgentButton extends StatelessWidget {
  const ManagementOpenAgentButton({
    super.key,
    required this.onPressed,
    required this.touch,
    this.label = 'Open Agent',
    this.values = const {},
    this.line = false,
    this.labelled = true,
    this.ground = true,
    this.height,
  });

  /// Instead of the usual one, to match the buttons beside it.
  final double? height;
  final VoidCallback? onPressed;
  final bool touch;
  final String label;
  final Map<String, String> values;

  /// In one line or a heading, not among the buttons of a card.
  final bool line;

  /// Without room for the words only the icon shows.
  final bool labelled;

  /// Off beside an answer that has no ground of its own, which it would hide.
  final bool ground;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final color = theme.brightness == Brightness.light
        ? const Color(0xFF1D4ED8)
        : ManagementColors.link;
    // A line or heading keeps its height on a phone, so only the width grows.
    final height =
        this.height ?? (line ? (touch ? 32.0 : 24.0) : (touch ? 44.0 : 28.0));
    final style = TextButton.styleFrom(
      foregroundColor: color,
      iconColor: color,
      backgroundColor: ground && !line ? color.withValues(alpha: 0.16) : null,
      padding: EdgeInsets.symmetric(horizontal: line ? 6 : 10),
      minimumSize: Size(touch ? 44 : 0, height),
      tapTargetSize: MaterialTapTargetSize.shrinkWrap,
      textStyle: theme.textTheme.labelMedium,
      visualDensity: this.height == null ? null : VisualDensity.standard,
      shape: this.height == null
          ? null
          : RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
    );
    if (!labelled) {
      return IconButton(
        tooltip: managementText(context, label, values),
        onPressed: onPressed,
        iconSize: 14,
        padding: EdgeInsets.zero,
        constraints: BoxConstraints.tight(Size(touch ? 44 : 24, height)),
        style: IconButton.styleFrom(
          foregroundColor: color,
          tapTargetSize: MaterialTapTargetSize.shrinkWrap,
        ),
        icon: const Icon(Icons.open_in_new),
      );
    }
    return TextButton.icon(
      style: style,
      onPressed: onPressed,
      icon: const Icon(Icons.open_in_new, size: 14),
      label: ManagementText(label, values: values, maxLines: 1),
    );
  }
}
