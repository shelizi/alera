import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:flutter/widgets.dart';

/// A page that belongs to no Project lies over the panes of the workbench,
/// below the tabs along their upper edge, so any of them leads back.
class WorkbenchCoverScope extends InheritedWidget {
  const WorkbenchCoverScope({
    super.key,
    required this.covered,
    required this.pinned,
    required super.child,
  });

  final bool covered;

  /// Stands before the tabs of the upper left pane.
  final Widget pinned;

  /// How much of the workbench stays uncovered at the top.
  static const double tabsHeight = AleraTokens.sidebarHeaderHeight + 1;

  static bool coveredOf(BuildContext context) =>
      context
          .dependOnInheritedWidgetOfExactType<WorkbenchCoverScope>()
          ?.covered ??
      false;

  static Widget? pinnedOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<WorkbenchCoverScope>()?.pinned;

  @override
  bool updateShouldNotify(WorkbenchCoverScope old) =>
      covered != old.covered || pinned != old.pinned;
}

/// The content of a pane. It stays mounted while a page covers it, so editors
/// and Terminals are not made again.
class WorkbenchCoveredContent extends StatelessWidget {
  const WorkbenchCoveredContent({super.key, required this.child});
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final covered = WorkbenchCoverScope.coveredOf(context);
    return ExcludeFocus(
      excluding: covered,
      child: Offstage(
        offstage: covered,
        child: TickerMode(enabled: !covered, child: child),
      ),
    );
  }
}
