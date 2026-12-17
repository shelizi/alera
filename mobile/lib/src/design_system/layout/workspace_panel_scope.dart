import 'package:flutter/widgets.dart';

/// A mounted workspace panel page shares the outer route, but is not allowed
/// to treat a hidden panel as the current interactive route.
class WorkspacePanelScope extends InheritedWidget {
  const WorkspacePanelScope({
    super.key,
    required this.isActive,
    required this.onClose,
    required super.child,
  });

  final bool Function() isActive;
  final VoidCallback onClose;

  static WorkspacePanelScope? maybeOf(BuildContext context) =>
      context.getInheritedWidgetOfExactType<WorkspacePanelScope>();

  static bool routeIsCurrent(BuildContext context) =>
      (maybeOf(context)?.isActive() ?? true) &&
      ModalRoute.of(context)?.isCurrent == true;

  /// Build-time visibility dependency, including offstage side-panel pages.
  static bool watchIsCurrent(BuildContext context) =>
      (context
              .dependOnInheritedWidgetOfExactType<WorkspacePanelScope>()
              ?.isActive() ??
          true) &&
      ModalRoute.of(context)?.isCurrent == true;

  @override
  bool updateShouldNotify(WorkspacePanelScope oldWidget) =>
      isActive != oldWidget.isActive || onClose != oldWidget.onClose;
}
