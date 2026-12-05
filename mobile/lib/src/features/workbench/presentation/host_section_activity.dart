import 'package:flutter/widgets.dart';

/// Visibility boundary for retained Host sections. The standalone screens
/// still work on their own routes; hidden sections may finish approved
/// requests but must not push an unexpected dialog or navigation route.
class HostSectionActivity extends InheritedWidget {
  const HostSectionActivity({
    super.key,
    required this.active,
    required super.child,
  });

  final bool active;

  static bool canNavigate(BuildContext context) =>
      context.mounted &&
      (context.getInheritedWidgetOfExactType<HostSectionActivity>()?.active ??
          true) &&
      (ModalRoute.of(context)?.isCurrent ?? true);

  @override
  bool updateShouldNotify(HostSectionActivity oldWidget) =>
      active != oldWidget.active;
}
