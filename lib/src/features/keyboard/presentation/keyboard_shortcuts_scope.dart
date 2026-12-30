import 'package:alera/src/app/providers.dart';
import 'package:alera/src/features/keyboard/application/keybinding_resolver.dart';
import 'package:alera/src/features/keyboard/domain/key_chord.dart';
import 'package:alera/src/features/keyboard/domain/keyboard_action.dart';
import 'package:alera/src/features/keyboard/presentation/keyboard_command_dispatcher.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// App-wide keyboard shortcut layer for everything outside a focused terminal.
///
/// A focused terminal handles its own keys (and intercepts Alera shortcuts via
/// [TerminalSurface]), so those events never bubble here. When focus is on the
/// sidebar, a dialog, or no editable field, unhandled chords bubble up to this
/// ancestor [Focus] and are dispatched.
class const KeyboardShortcutsScope({
  super.key,
  required final Widget child,

  /// The actions of a window that has only some of them. Null is all.
  final Set<KeyboardActionId>? only,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    return Focus(
      canRequestFocus: false,
      onKeyEvent: (node, event) => _handleKey(context, ref, event),
      child: child,
    );
  }

  KeyEventResult _handleKey(
    BuildContext context,
    WidgetRef ref,
    KeyEvent event,
  ) {
    if (event is! KeyDownEvent) {
      return KeyEventResult.ignored;
    }
    final keyboard = ref.read(settingsControllerProvider).keyboard;
    final resolver = KeybindingResolver(settings: keyboard);
    final modifiers = KeyModifierState.fromKeyboard(.instance);
    final resolved = resolver.resolveAction(event, modifiers);
    if (resolved == null || !(only?.contains(resolved.id) ?? true)) {
      return KeyEventResult.ignored;
    }
    if (resolved.id == KeyboardActionId.findInRoom &&
        !ManagementRoomSearchShortcutScope.hasFocusedWidget) {
      return KeyEventResult.ignored;
    }
    KeyboardCommandDispatcher(ref: ref, context: context).dispatch(resolved.id);
    return KeyEventResult.handled;
  }
}
