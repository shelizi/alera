import 'package:flutter/widgets.dart';

/// The group a settings search jumped to, so that a folded part of it opens.
class const SettingsSearchTarget({
  super.key,
  required final String? groupId,
  required super.child,
}) extends InheritedWidget {
  static String? of(BuildContext context) => context
      .dependOnInheritedWidgetOfExactType<SettingsSearchTarget>()
      ?.groupId;

  @override
  bool updateShouldNotify(SettingsSearchTarget oldWidget) =>
      groupId != oldWidget.groupId;
}
