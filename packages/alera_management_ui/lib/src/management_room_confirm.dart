import 'package:flutter/material.dart';

import 'management_colors.dart';
import 'management_localizations.dart';
import 'management_main_button.dart';

/// Each of the first two sends its answer at once.
class ManagementConfirmButtons extends StatelessWidget {
  const ManagementConfirmButtons({
    super.key,
    required this.onAgree,
    required this.onRefuse,
    this.onWrite,
    this.sending = false,
    this.touch = false,
  });
  final VoidCallback? onAgree;
  final VoidCallback? onRefuse;

  /// Shows the field for an own answer. Null for an older Host.
  final VoidCallback? onWrite;
  final bool sending;
  final bool touch;

  @override
  Widget build(BuildContext context) {
    final height = Size(0, touch ? 44 : 32);
    final padding = EdgeInsets.symmetric(horizontal: touch ? 16 : 12);
    return Wrap(
      spacing: 8,
      runSpacing: 8,
      crossAxisAlignment: WrapCrossAlignment.center,
      children: [
        ManagementMainButton(
          key: const Key('management-room-agree'),
          label: sending ? 'Sending…' : 'Agree',
          icon: Icons.check,
          color: ManagementColors.mine,
          touch: touch,
          onPressed: onAgree,
        ),
        OutlinedButton(
          key: const Key('management-room-refuse'),
          style: OutlinedButton.styleFrom(
            minimumSize: height,
            padding: padding,
            tapTargetSize: MaterialTapTargetSize.shrinkWrap,
          ),
          onPressed: onRefuse,
          child: const ManagementText("Don't"),
        ),
        if (onWrite case final write?)
          TextButton(
            key: const Key('management-room-write'),
            style: TextButton.styleFrom(
              minimumSize: height,
              padding: padding,
              tapTargetSize: MaterialTapTargetSize.shrinkWrap,
            ),
            onPressed: sending ? null : write,
            child: const ManagementText('Type an Answer'),
          ),
      ],
    );
  }
}
