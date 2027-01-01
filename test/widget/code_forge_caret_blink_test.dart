import 'dart:io';

import 'package:code_forge/code_forge.dart' as code_forge;
import 'package:code_forge/src/rust/frb_generated.dart' as code_forge_rust;
import 'package:flutter/material.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart'
    show ExternalLibrary;
import 'package:flutter_test/flutter_test.dart';

void main() {
  final dll = Platform.environment['ALERA_CODE_FORGE_TEST_DLL'];
  final canRun = Platform.isWindows && dll != null && File(dll).existsSync();
  setUpAll(() async {
    if (!canRun) return;
    await code_forge_rust.RustLib.init(
      externalLibrary: ExternalLibrary.open(dll),
    );
  });
  testWidgets('a resting editor asks for no display frames', (tester) async {
    final controller = code_forge.CodeForgeController();
    final focus = FocusNode();
    addTearDown(controller.dispose);
    addTearDown(focus.dispose);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 800,
            height: 480,
            child: code_forge.CodeForge(
              controller: controller,
              focusNode: focus,
              initialText: 'Test document\n',
              autoFocus: true,
              enableFolding: false,
              enableGuideLines: false,
              enableNativeSyntax: false,
            ),
          ),
        ),
      ),
    );
    // Let the opening animations and delayed work finish.
    for (var i = 0; i < 20; i++) {
      await tester.pump(const Duration(milliseconds: 250));
    }

    expect(focus.hasFocus, isTrue);
    expect(tester.binding.transientCallbackCount, 0);

    // The editor loads fonts, which asks for one more layout when they arrive.
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 500)),
    );
    await tester.pumpAndSettle();
    await tester.pumpWidget(const SizedBox());
    await tester.pumpAndSettle();
  }, skip: !canRun);
}
