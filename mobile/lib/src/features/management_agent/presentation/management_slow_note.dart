import 'package:alera_mobile/src/features/management_agent/domain/mobile_management_policy.dart';
import 'package:flutter/material.dart';

/// Says that the computer is slow while the page stays usable. The page keeps
/// its place in the tree, so nothing typed is lost.
class const ManagementSlowNote({
  super.key,
  required final bool slow,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Stack(
    fit: .passthrough,
    children: [
      child,
      if (slow)
        Positioned(
          top: 0,
          left: 0,
          right: 0,
          child: IgnorePointer(
            child: Material(
              color: Theme.of(context).colorScheme.surfaceContainerHighest,
              child: Text(
                mobileManagementSlowMessage,
                textAlign: TextAlign.center,
                style: Theme.of(context).textTheme.bodySmall,
              ),
            ),
          ),
        ),
    ],
  );
}
