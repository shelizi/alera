import 'package:alera_web/src/features/workbench/domain/workbench_command.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

/// The command run by [keys], the last of which is the one that is pressed.
Future<WorkbenchCommand?> _run(
  WidgetTester tester,
  List<LogicalKeyboardKey> keys,
  TargetPlatform platform,
) async {
  for (final key in keys) {
    await tester.sendKeyDownEvent(key);
  }
  final command = WorkbenchCommand.matching(
    keys.last,
    HardwareKeyboard.instance,
    platform,
  );
  for (final key in keys.reversed) {
    await tester.sendKeyUpEvent(key);
  }
  return command;
}

void main() {
  const ctrl = LogicalKeyboardKey.controlLeft;
  const shift = LogicalKeyboardKey.shiftLeft;
  const alt = LogicalKeyboardKey.altLeft;
  const meta = LogicalKeyboardKey.metaLeft;
  const p = LogicalKeyboardKey.keyP;

  testWidgets('modifiers have to match exactly', (tester) async {
    Future<WorkbenchCommand?> run(List<LogicalKeyboardKey> keys) =>
        _run(tester, keys, .windows);
    expect(await run([ctrl, p]), WorkbenchCommand.quickOpen);
    expect(await run([ctrl, shift, p]), WorkbenchCommand.commandPalette);
    expect(await run([p]), isNull);
    expect(await run([meta, p]), isNull);
    // What a terminal needs stays with the terminal.
    expect(await run([ctrl, LogicalKeyboardKey.keyC]), isNull);
    expect(await run([ctrl, LogicalKeyboardKey.keyD]), isNull);
    expect(
      await run([ctrl, alt, LogicalKeyboardKey.keyT]),
      WorkbenchCommand.newTerminal,
    );
  });

  testWidgets('macOS uses Command', (tester) async {
    expect(await _run(tester, [meta, p], .macOS), WorkbenchCommand.quickOpen);
    expect(await _run(tester, [ctrl, p], .macOS), isNull);
  });

  test('no key runs two commands', () {
    final seen = <String>{};
    for (final command in WorkbenchCommand.values) {
      for (final binding in command.bindings) {
        expect(
          seen.add(binding.label(.windows)),
          isTrue,
          reason: command.label,
        );
      }
    }
    expect(WorkbenchCommand.quickOpen.shortcut(.windows), 'Ctrl+P');
    expect(WorkbenchCommand.openAgents.shortcut(.windows), isNull);
  });
}
