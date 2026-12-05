import 'package:alera_mobile/src/design_system/forms/alera_search_field.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_outline.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_smart_edit.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_text_editor_screen.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('new line preserves actual leading spaces/tabs and CRLF', () {
    const original = TextEditingValue(
      text: 'head\r\n\t  😀abc',
      selection: TextSelection.collapsed(offset: 14),
    );
    final result = newIndentedMobileWorkspaceLine(original)!;
    expect(result.text, 'head\r\n\t  😀abc\r\n\t  ');
    expect(result.selection.extentOffset, result.text.length);
    final replaced = newIndentedMobileWorkspaceLine(
      const TextEditingValue(
        text: '  abc\nnext',
        selection: TextSelection(baseOffset: 5, extentOffset: 2),
      ),
    )!;
    expect(replaced.text, '  \n  \nnext');
    expect(replaced.selection.extentOffset, 5);
  });

  test('smart edit guards composition and malformed boundaries', () {
    const composing = TextEditingValue(
      text: '  注音',
      selection: TextSelection.collapsed(offset: 4),
      composing: TextRange(start: 2, end: 4),
    );
    expect(newIndentedMobileWorkspaceLine(composing), isNull);
    expect(toggleMobileWorkspaceComment(composing, path: 'file.rs'), isNull);
    for (final text in ['😀', '\r\n']) {
      final value = TextEditingValue(
        text: text,
        selection: const TextSelection.collapsed(offset: 1),
      );
      expect(newIndentedMobileWorkspaceLine(value), isNull);
      expect(toggleMobileWorkspaceComment(value, path: 'file.rs'), isNull);
    }
    const full = TextEditingValue(
      text: ' abc',
      selection: TextSelection.collapsed(offset: 4),
    );
    expect(
      () => newIndentedMobileWorkspaceLine(full, maxBytes: 5),
      throwsFormatException,
    );
    expect(
      () => toggleMobileWorkspaceComment(full, path: 'file.rs', maxBytes: 6),
      throwsFormatException,
    );
  });

  test(
    'line comments preserve reversed ranges, skip blank lines and undo exactly',
    () {
      const original = TextEditingValue(
        text: '  a\r\n\tb\r\n\r\nlast',
        selection: TextSelection(baseOffset: 11, extentOffset: 0),
      );
      final commented = toggleMobileWorkspaceComment(
        original,
        path: 'file.rs',
      )!;
      expect(commented.text, '  // a\r\n\t// b\r\n\r\nlast');
      expect(commented.selection.baseOffset, 17);
      expect(commented.selection.extentOffset, 0);
      final restored = toggleMobileWorkspaceComment(
        commented,
        path: 'file.rs',
      )!;
      expect(restored, original);
      expect(mobileWorkspaceCommentSyntax('settings.toml')?.prefix, '#');
      expect(mobileWorkspaceCommentSyntax('main.py')?.prefix, '#');
      expect(mobileWorkspaceCommentSyntax('settings.json'), isNull);
      expect(mobileWorkspaceCommentSyntax('settings.jsonc')?.prefix, '//');
      expect(mobileWorkspaceCommentSyntax('.gitignore')?.prefix, '#');
    },
  );

  test(
    'CSS and XML comment roundtrip preserves trailing whitespace and CRLF',
    () {
      const original = TextEditingValue(
        text: '  color: red;  \r\n',
        selection: TextSelection.collapsed(offset: 9),
      );
      final commented = toggleMobileWorkspaceComment(
        original,
        path: 'style.css',
      )!;
      expect(commented.text, '  /* color: red;   */\r\n');
      expect(
        toggleMobileWorkspaceComment(commented, path: 'style.css'),
        original,
      );
      const unsafe = TextEditingValue(
        text: '<!--existing--> <p/>',
        selection: TextSelection.collapsed(offset: 0),
      );
      expect(
        () => toggleMobileWorkspaceComment(unsafe, path: 'page.html'),
        throwsFormatException,
      );
    },
  );

  test('local Rust outline excludes commented declarations and preserves exact offsets', () async {
    const text =
        '/*\nfn fake() {}\n*/\n'
        'pub(crate) struct Thing {}\r\n'
        'pub async fn execute() {}\r\n'
        'fn same() {}\nfn same() {}\n';
    final result = await compute(buildMobileWorkspaceOutline, (
      text: text,
      language: 'rust',
    ));
    expect(result.symbols.map((symbol) => symbol.name), [
      'Thing',
      'execute',
      'same',
      'same',
    ]);
    for (final symbol in result.symbols) {
      expect(
        text.substring(symbol.offset, symbol.offset + symbol.name.length),
        symbol.name,
      );
    }
    expect(result.symbols[2].offset, isNot(result.symbols[3].offset));
  });

  test('Python and Dart declarations use real name offsets', () {
    const python =
        '"""documentation\n'
        'def fake():\n    pass\n"""\n'
        'class A:\n    async def run(self):\n        pass\n';
    final py = buildMobileWorkspaceOutline((text: python, language: 'python'));
    expect(py.symbols.map((symbol) => symbol.name), ['A', 'run']);
    const dart =
        'class Box {}\nvoid id() {}\nFuture<void> getData() async {}\n';
    final result = buildMobileWorkspaceOutline((text: dart, language: 'dart'));
    expect(result.symbols.map((symbol) => symbol.name), [
      'Box',
      'id',
      'getData',
    ]);
    expect(result.symbols[1].offset, dart.indexOf('id()'));
  });

  test('Markdown outline skips fenced headings and bounds result count', () {
    const text = '# Intro\r\n~~~python\n# not a heading\n~~~\n## 中文 ##\n';
    final result = buildMobileWorkspaceOutline((
      text: text,
      language: 'markdown',
    ));
    expect(result.symbols.map((symbol) => symbol.name), ['Intro', '中文']);
    expect(result.symbols.last.offset, text.indexOf('中文'));
    final dense = List.generate(1001, (i) => '# item $i').join('\n');
    final limited = buildMobileWorkspaceOutline((
      text: dense,
      language: 'markdown',
    ));
    expect(limited.symbols.length, maxMobileOutlineSymbols);
    expect(limited.limited, isTrue);
    expect(
      buildMobileWorkspaceOutline((text: 'x' * 4097, language: 'rust'))
          .tooLarge,
      isTrue,
    );
  });

  final fieldFinder = find.byKey(const ValueKey('workspace-text-editor'));
  TextEditingController draft(WidgetTester tester) =>
      tester.widget<TextField>(fieldFinder).controller!;

  Future<void> openEditor(WidgetTester tester, String path, String text) async {
    await tester.pumpWidget(
      ProviderScope(
        child: MaterialApp(
          home: WorkspaceTextEditorScreen(
            hostId: 'host',
            workspaceId: 'workspace',
            relativePath: path,
            originalText: text,
            originalSha256: 'original',
          ),
        ),
      ),
    );
    await tester.pump(const Duration(milliseconds: 600));
  }

  Future<void> menu(WidgetTester tester, String label) async {
    await tester.tap(find.byTooltip('Editor actions'));
    await tester.pumpAndSettle();
    await tester.tap(find.text(label));
    await tester.pumpAndSettle();
  }

  testWidgets(
    'indented newline works through editor button and hardware Enter',
    (tester) async {
      await openEditor(tester, 'sample.txt', '  abc');
      await tester.showKeyboard(fieldFinder);
      draft(tester).selection = const TextSelection.collapsed(offset: 5);
      await tester.pump();
      await tester.tap(find.byTooltip('Insert indented newline'));
      await tester.pumpAndSettle();
      expect(draft(tester).text, '  abc\n  ');
      await tester.pump(const Duration(milliseconds: 600));
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(draft(tester).text, '  abc\n  \n  ');
      await tester.pump(const Duration(milliseconds: 600));
      await menu(tester, 'Undo');
      expect(draft(tester).text, '  abc\n  ');
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'hardware comment toggle and native undo share the same draft history',
    (tester) async {
      await openEditor(tester, 'sample.py', '  print(1)');
      await tester.showKeyboard(fieldFinder);
      draft(tester).selection = const TextSelection.collapsed(offset: 2);
      await tester.pump();
      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.slash);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      await tester.pumpAndSettle();
      expect(draft(tester).text, '  # print(1)');
      await tester.pump(const Duration(milliseconds: 600));
      await menu(tester, 'Undo');
      expect(draft(tester).text, '  print(1)');
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'outline filters and navigates exact symbol without marking draft dirty',
    (tester) async {
      tester.view.physicalSize = const Size(390, 640);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      addTearDown(tester.view.resetViewInsets);
      final text = '# First\n${'plain text\n' * 80}## Target\n';
      await openEditor(tester, 'readme.md', text);
      await tester.tap(find.byTooltip('Editor actions'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Local outline'));
      await tester.pump(const Duration(milliseconds: 400));
      for (
        var attempt = 0;
        attempt < 10 && find.text('Target').evaluate().isEmpty;
        attempt++
      ) {
        await tester.runAsync(() async {
          await Future<void>.delayed(const Duration(milliseconds: 100));
        });
        await tester.pump();
      }
      expect(find.text('Target'), findsOneWidget);
      await tester.pumpAndSettle();
      await tester.enterText(
        find.descendant(
          of: find.byType(AleraSearchField),
          matching: find.byType(EditableText),
        ),
        'target',
      );
      tester.view.viewInsets = const FakeViewPadding(bottom: 320);
      await tester.pumpAndSettle();
      expect(find.text('First'), findsNothing);
      await tester.ensureVisible(find.text('Target'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Target'));
      tester.view.resetViewInsets();
      await tester.pumpAndSettle();
      final offset = text.indexOf('Target');
      expect(
        draft(tester).selection,
        TextSelection(
          baseOffset: offset,
          extentOffset: offset + 'Target'.length,
        ),
      );
      expect(draft(tester).text, text);
      expect(tester.takeException(), isNull);
    },
  );
}
