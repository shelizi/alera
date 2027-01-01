import 'package:alera_web/src/features/workbench/presentation/command_palette.dart';
import 'package:alera_web/src/features/workbench/presentation/workbench_shortcuts.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

/// Whether the page took Ctrl+P, which keeps the browser from printing.
Future<bool> _print(WidgetTester tester) async {
  await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
  final taken = await tester.sendKeyDownEvent(LogicalKeyboardKey.keyP);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.keyP);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
  await tester.pump();
  return taken;
}

Future<void> _show(WidgetTester tester) async {
  await tester.pumpWidget(
    ProviderScope(
      child: MaterialApp(
        home: WorkbenchShortcuts(
          commands: () => const {},
          child: const WorkbenchShortcutListener(child: Scaffold()),
        ),
      ),
    ),
  );
  showDialog<void>(
    context: tester.element(find.byType(Scaffold)),
    builder: (_) => QuickOpen(
      runtimeId: 'host',
      workspaceId: null,
      icon: Icons.description,
      folders: const {},
      onOpen: (_, _) {},
    ),
  ).ignore();
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('without a workspace it says why nothing is found', (
    tester,
  ) async {
    await _show(tester);

    expect(find.text('Open a workspace to search its files.'), findsOneWidget);
  });

  testWidgets('the shortcut below a dialog leads back to the input', (
    tester,
  ) async {
    await _show(tester);
    await tester.enterText(find.byType(TextField), 'readme');
    await tester.pump(const Duration(milliseconds: 100));

    expect(await _print(tester), isTrue);

    final input = tester.widget<TextField>(find.byType(TextField));
    expect(input.focusNode!.hasFocus, isTrue);
    expect(
      input.controller!.selection,
      const TextSelection(baseOffset: 0, extentOffset: 6),
    );
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.byType(QuickOpen), findsNothing);
  });
}
