import 'package:alera_web/src/features/workbench/domain/workbench_command.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

typedef WorkbenchCommands = Map<WorkbenchCommand, VoidCallback>;

/// Runs the command of a shortcut. Keys reach it from whatever has the focus,
/// except a terminal, which asks [handle] before it takes a key for itself.
class const WorkbenchShortcuts({
  super.key,

  /// What can be done right now. A command that is missing has no shortcut, so
  /// its keys go to the browser or the terminal.
  required final WorkbenchCommands Function() commands,
  required super.child,
}) extends InheritedWidget {
  static KeyEventResult handle(BuildContext context, KeyEvent event) =>
      context.getInheritedWidgetOfExactType<WorkbenchShortcuts>()?._handle(
        event,
      ) ??
      .ignored;

  KeyEventResult _handle(KeyEvent event) {
    if (event is! KeyDownEvent) return .ignored;
    final command = WorkbenchCommand.matching(
      event.logicalKey,
      HardwareKeyboard.instance,
      defaultTargetPlatform,
    );
    final run = commands()[command];
    if (run == null) return .ignored;
    run();
    return .handled;
  }

  @override
  bool updateShouldNotify(WorkbenchShortcuts old) => false;
}

/// Hands every key its descendants leave alone to [WorkbenchShortcuts].
class const WorkbenchShortcutListener({super.key, required final Widget child})
    extends StatefulWidget {
  @override
  State<WorkbenchShortcutListener> createState() => _ListenerState();
}

class _ListenerState extends State<WorkbenchShortcutListener> {
  @override
  void initState() {
    super.initState();
    HardwareKeyboard.instance.addHandler(_keepFromPrinting);
  }

  @override
  void dispose() {
    HardwareKeyboard.instance.removeHandler(_keepFromPrinting);
    super.dispose();
  }

  /// The browser prints the page for a Quick Open shortcut nobody took, which
  /// happens below a dialog. A key taken here is not given to the browser,
  /// and still reaches whatever has the focus.
  bool _keepFromPrinting(KeyEvent event) =>
      event is! KeyUpEvent &&
      WorkbenchCommand.quickOpen.bindings.any(
        (binding) => binding.matches(
          event.logicalKey,
          HardwareKeyboard.instance,
          platform: defaultTargetPlatform,
        ),
      );

  @override
  Widget build(BuildContext context) => FocusScope(
    // Without a focused widget no key would arrive here at all.
    autofocus: true,
    onKeyEvent: (_, event) => WorkbenchShortcuts.handle(context, event),
    child: widget.child,
  );
}
