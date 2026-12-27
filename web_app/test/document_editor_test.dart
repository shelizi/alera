import 'package:alera_web/src/features/workbench/application/document_drafts.dart';
import 'package:alera_web/src/features/workbench/presentation/document_editor.dart';
import 'package:alera_web/src/features/workbench/presentation/document_find_bar.dart';
import 'package:alera_web/src/features/workbench/presentation/document_text_controller.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

const DocumentKey _key = (
  runtimeId: 'host',
  workspaceId: 'workspace',
  path: 'notes.txt',
);

Future<void> _press(WidgetTester tester, LogicalKeyboardKey key) async {
  await tester.sendKeyDownEvent(.controlLeft);
  await tester.sendKeyEvent(key);
  await tester.sendKeyUpEvent(.controlLeft);
  await tester.pump();
  await tester.pump();
}

void main() {
  testWidgets('Find takes the keyboard from the text and marks the matches', (
    tester,
  ) async {
    final controller = DocumentEditorController();
    addTearDown(controller.dispose);
    await tester.pumpWidget(
      ProviderScope(
        child: MaterialApp(
          home: Scaffold(
            body: DocumentEditor(
              document: _key,
              draft: DocumentDraft.empty('0').withText('one url\ntwo url'),
              controller: controller,
              line: 1,
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    final code = tester
        .widgetList<TextField>(find.byType(TextField))
        .firstWhere((field) => field.controller is DocumentTextController);
    expect(code.focusNode!.hasFocus, isTrue);

    await _press(tester, .keyF);
    expect(find.byType(DocumentFindBar), findsOneWidget);
    expect(code.focusNode!.hasFocus, isFalse);

    tester.testTextInput.enterText('url');
    await tester.pump();
    expect(find.text('1/2'), findsOneWidget);
    expect(code.controller!.text, 'one url\ntwo url');
    final marked = <String>[];
    code.controller!
        .buildTextSpan(
          context: tester.element(find.byType(DocumentEditor)),
          withComposing: false,
        )
        .visitChildren((span) {
          if (span case TextSpan(
            :final text?,
            style: TextStyle(backgroundColor: _?),
          )) {
            marked.add(text);
          }
          return true;
        });
    expect(marked, ['url', 'url']);

    await tester.sendKeyEvent(.enter);
    await tester.pump();
    expect(find.text('2/2'), findsOneWidget);

    await tester.sendKeyEvent(.escape);
    await tester.pump();
    await tester.pump();
    expect(find.byType(DocumentFindBar), findsNothing);
    expect(code.focusNode!.hasFocus, isTrue);
    await tester.pump(const Duration(seconds: 1));
  });
}
