import 'dart:io';

import 'package:alera/src/features/settings/application/settings_controller.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/features/workbench/application/workbench_providers.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/features/workbench/presentation/workspace_editor_surface.dart';
import 'package:code_forge/code_forge.dart' as code_forge;
import 'package:code_forge/src/rust/frb_generated.dart' as code_forge_rust;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';
import 'package:flutter_test/flutter_test.dart';

/// Needs the editor's own native library:
/// ALERA_CODE_FORGE_TEST_DLL=D:\\c\\t\\debug\\code_forge.dll flutter test ...
/// The editor's cursor never stops asking for frames.
Future<void> settle(WidgetTester tester) async {
  for (var n = 0; n < 10; n++) {
    await tester.pump(const Duration(milliseconds: 50));
  }
}

void main() {
  final dll = Platform.environment['ALERA_CODE_FORGE_TEST_DLL'];
  final canRun = dll != null && File(dll).existsSync();
  setUpAll(() async {
    if (!canRun) return;
    await code_forge_rust.RustLib.init(
      externalLibrary: ExternalLibrary.open(dll),
    );
  });

  testWidgets('the prompt box takes the keyboard from the editor', (
    tester,
  ) async {
    final registry = EditorSessionRegistry();
    final now = DateTime(2027);
    final workspace = Workspace(
      id: 'w',
      projectId: 'p',
      name: 'main',
      path: '/repo',
      kind: .main,
      status: .active,
      createdAt: now,
      updatedAt: now,
    );
    final tab = WorkspaceTabRecord(
      id: 't',
      workspaceId: 'w',
      kind: .editor,
      title: 'a.txt',
      payload: const {'filePath': 'a.txt'},
      createdAt: now,
      updatedAt: now,
    );
    registry.documentFor('t')
      ..attachFile(workspacePath: '/repo', relativePath: 'a.txt')
      ..currentText = 'keep me';
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          settingsControllerProvider.overrideWithValue(AleraSettings.defaults),
          editorSessionRegistryProvider.overrideWithValue(registry),
        ],
        child: MaterialApp(
          home: Scaffold(
            body: WorkspaceEditorSurface(
              workspace: workspace,
              tab: tab,
              autofocus: true,
              onOpenMarkdownViewerTab: (_) {},
            ),
          ),
        ),
      ),
    );
    await settle(tester);
    final editor = tester.widget<code_forge.CodeForge>(
      find.byType(code_forge.CodeForge),
    );
    editor.focusNode!.requestFocus();
    await settle(tester);
    expect(editor.focusNode!.hasPrimaryFocus, isTrue);
    editor.controller!.selection = const TextSelection(
      baseOffset: 0,
      extentOffset: 4,
    );

    registry.runNavigationCommand('t', .editorAssist);
    await settle(tester);
    expect(editor.focusNode!.hasFocus, isFalse);
    // To whatever has the keyboard, as typing does.
    tester.testTextInput.enterText('fix this');
    await tester.pump();
    final prompt = find.byType(TextField);
    expect(tester.widget<TextField>(prompt).controller!.text, 'fix this');
    expect(editor.controller!.text, 'keep me');

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle(tester);
    expect(prompt, findsNothing);
    expect(editor.focusNode!.hasPrimaryFocus, isTrue);
    await tester.pumpWidget(const SizedBox());
    // The editor loads fonts in real time, and the notice of the engine about
    // them asks for one more frame.
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 500)),
    );
    await settle(tester);
  }, skip: !canRun);
}
