import 'package:alera/src/features/keyboard/application/keybinding_resolver.dart';
import 'package:alera/src/features/keyboard/domain/key_chord.dart';
import 'package:alera/src/features/keyboard/domain/keyboard_action.dart';
import 'package:alera/src/features/keyboard/domain/keyboard_shortcut_settings.dart';
import 'package:alera/src/features/workbench/presentation/workspace_editor_surface.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:xterm2/xterm.dart';

void main() {
  test('plain s and Shift+s do not resolve as Alera shortcuts', () {
    final down = KeyDownEvent(
      physicalKey: PhysicalKeyboardKey.keyS,
      logicalKey: LogicalKeyboardKey.keyS,
      timeStamp: Duration.zero,
      character: 's',
    );
    for (final platform in KeyboardPlatform.values) {
      final resolver = KeybindingResolver(
        settings: KeyboardShortcutSettings.defaults,
        platform: platform,
      );
      expect(
        resolver.resolveAction(down, const KeyModifierState()),
        isNull,
        reason: 'plain s on $platform',
      );
      expect(
        resolver.resolveAction(down, const KeyModifierState(shift: true)),
        isNull,
        reason: 'Shift+s on $platform',
      );
    }
    expect(
      workspaceEditorIsSaveShortcut(
        down,
        controlPressed: false,
        metaPressed: false,
      ),
      isFalse,
    );
  });

  for (final platform in [TargetPlatform.windows, TargetPlatform.macOS]) {
    testWidgets('plain s reaches terminal after save shortcut on $platform', (
      tester,
    ) async {
      debugDefaultTargetPlatformOverride = platform;
      try {
        final mac = platform == TargetPlatform.macOS;
        final output = <String>[];
        final terminal = Terminal(
          platform: mac
              ? TerminalTargetPlatform.macos
              : TerminalTargetPlatform.windows,
          onOutput: output.add,
        );
        var saveCalls = 0;
        await tester.pumpWidget(
          MaterialApp(
            home: Scaffold(
              body: TerminalView(
                terminal,
                autofocus: true,
                onKeyEvent: (_, event) {
                  if (event is KeyDownEvent &&
                      event.logicalKey == LogicalKeyboardKey.keyS &&
                      (mac
                          ? HardwareKeyboard.instance.isMetaPressed
                          : HardwareKeyboard.instance.isControlPressed)) {
                    saveCalls++;
                    return KeyEventResult.handled;
                  }
                  return KeyEventResult.ignored;
                },
              ),
            ),
          ),
        );
        await tester.tap(find.byType(TerminalView));
        await tester.pump();

        final modifier = mac
            ? LogicalKeyboardKey.metaLeft
            : LogicalKeyboardKey.controlLeft;
        await tester.sendKeyDownEvent(modifier);
        await tester.sendKeyDownEvent(LogicalKeyboardKey.keyS, character: 's');
        await tester.sendKeyUpEvent(LogicalKeyboardKey.keyS);
        await tester.sendKeyUpEvent(modifier);
        expect(saveCalls, 1);
        expect(output, isEmpty);

        await tester.sendKeyDownEvent(LogicalKeyboardKey.keyS, character: 's');
        // The key is left to the system's input method, which types the
        // character through the native text input.
        expect(output, isEmpty);
        tester.testTextInput.enterText('s');
        await tester.pump();
        await tester.sendKeyUpEvent(LogicalKeyboardKey.keyS);
        expect(output.join(), 's');
        expect(saveCalls, 1);
      } finally {
        debugDefaultTargetPlatformOverride = null;
      }
    });
  }
}
