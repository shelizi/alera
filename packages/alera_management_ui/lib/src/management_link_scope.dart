import 'package:flutter/widgets.dart';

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
  const ManagementOfflineHold({super.key, required this.child});
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final offline = ManagementLinkScope.offlineOf(context);
    // The same widgets either way, or what was typed inside would be lost.
    return Opacity(
      opacity: offline ? 0.5 : 1,
      child: IgnorePointer(ignoring: offline, child: child),
    );
  }
}
