import 'package:flutter/widgets.dart';

/// Connects the app-wide Find in Room command to the focused group chat.
class ManagementRoomSearchShortcutScope extends InheritedWidget {
  const ManagementRoomSearchShortcutScope({
    super.key,
    required this.onFind,
    required super.child,
  });

  final VoidCallback onFind;

  /// Whether the widget that owns keyboard focus is inside a group chat.
  static bool get hasFocusedWidget => _focusedScope != null;

  /// Runs the command for the widget that currently owns keyboard focus.
  static bool invokeForFocusedWidget() {
    final scope = _focusedScope;
    if (scope == null) return false;
    scope.onFind();
    return true;
  }

  static ManagementRoomSearchShortcutScope? get _focusedScope {
    final context = FocusManager.instance.primaryFocus?.context;
    if (context == null) return null;
    return context
        .getInheritedWidgetOfExactType<ManagementRoomSearchShortcutScope>();
  }

  @override
  bool updateShouldNotify(ManagementRoomSearchShortcutScope oldWidget) =>
      onFind != oldWidget.onFind;
}
