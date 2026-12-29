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
