import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_colors.dart';
import 'management_localizations.dart';
import 'management_main_button.dart';

ButtonStyle _refuseStyle(bool touch) => OutlinedButton.styleFrom(
  minimumSize: Size(0, touch ? 44 : 32),
  padding: EdgeInsets.symmetric(horizontal: touch ? 16 : 12),
  tapTargetSize: MaterialTapTargetSize.shrinkWrap,
);

/// The same two buttons once nobody can press them any more, so the card keeps
/// its look. The one in [chosen] is filled and has the tick.
class ManagementConfirmAnswer extends StatelessWidget {
  const ManagementConfirmAnswer({
    super.key,
    required this.options,
    required this.chosen,
    this.touch = false,
  });
  final List<ManagementRoomOption> options;
  final Set<int> chosen;
  final bool touch;

  @override
  Widget build(BuildContext context) => Wrap(
    spacing: 8,
    runSpacing: 8,
    children: [
      for (final (at, option) in options.indexed)
        Semantics(
          key: ValueKey('management-room-choice-0-$at'),
          checked: chosen.contains(at),
          inMutuallyExclusiveGroup: true,
          child: chosen.contains(at)
              ? ManagementMainButton(
                  label: option.label,
                  icon: Icons.check,
                  color: ManagementColors.mine,
                  touch: touch,
                  onPressed: null,
                )
              : OutlinedButton(
                  style: _refuseStyle(touch),
                  onPressed: null,
                  child: ManagementText(option.label),
                ),
        ),
    ],
  );
}

/// Each of the first two sends its answer at once.
class ManagementConfirmButtons extends StatelessWidget {
  const ManagementConfirmButtons({
    super.key,
    required this.onAgree,
    required this.onRefuse,
    this.onWrite,
    this.sending = false,
    this.touch = false,
    this.agreeLabel = 'Agree',
    this.refuseLabel,
  });
  final String agreeLabel;

  /// Null keeps the usual words.
  final String? refuseLabel;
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
          label: sending ? 'Sending…' : agreeLabel,
          icon: Icons.check,
          color: ManagementColors.mine,
          touch: touch,
          onPressed: onAgree,
        ),
        OutlinedButton(
          key: const Key('management-room-refuse'),
          style: _refuseStyle(touch),
          onPressed: onRefuse,
          child: ManagementText(refuseLabel ?? "Don't"),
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
