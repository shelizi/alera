import 'package:flutter/material.dart';

import 'management_localizations.dart';

/// Whether the Host cannot be asked at the moment. What was loaded stays on
/// screen, and only what needs the Host is disabled.
class ManagementLinkScope extends InheritedWidget {
  const ManagementLinkScope({
    super.key,
    required this.offline,
    required super.child,
  });
  final bool offline;

  static bool offlineOf(BuildContext context) =>
      context
          .dependOnInheritedWidgetOfExactType<ManagementLinkScope>()
          ?.offline ??
      false;

  @override
  bool updateShouldNotify(ManagementLinkScope old) => old.offline != offline;
}

/// Shows its child as it was, but out of reach, while offline.
class ManagementOfflineHold extends StatelessWidget {
  const ManagementOfflineHold({super.key, this.reason, required this.child});
  final Widget child;

  /// Said below it while offline, where it is not clear why it does nothing.
  final String? reason;

  @override
  Widget build(BuildContext context) {
    final offline = ManagementLinkScope.offlineOf(context);
    // The same widgets either way, or what was typed inside would be lost.
    final held = Opacity(
      opacity: offline ? 0.5 : 1,
      child: IgnorePointer(ignoring: offline, child: child),
    );
    final reason = this.reason;
    if (reason == null) return held;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        // A long request still scrolls within the room it is given.
        Flexible(child: held),
        if (offline)
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
            child: ManagementText(
              reason,
              style: Theme.of(context).textTheme.bodySmall,
            ),
          ),
      ],
    );
  }
}
