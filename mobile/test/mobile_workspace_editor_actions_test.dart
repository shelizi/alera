import 'package:alera_mobile/src/features/workbench/presentation/mobile_workspace_go_to_line_dialog.dart';
import 'package:alera_mobile/src/app/localization/mobile_locale.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:alera_mobile/src/design_system/forms/alera_search_field.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_editor_actions.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_editor_tab_size_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_syntax.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_text_editor_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'invalid line follows the locale and preserves the entered number',
    (tester) async {
      final language = ValueNotifier<Locale>(const Locale('en'));
      addTearDown(language.dispose);
      await tester.pumpWidget(
        ValueListenableBuilder<Locale>(
          valueListenable: language,
          builder: (_, value, _) => MaterialApp(
            locale: value,
            supportedLocales: const [Locale('en'), Locale('ja')],
            localizationsDelegates: GlobalMaterialLocalizations.delegates,
            home: const Scaffold(
              body: MobileWorkspaceGoToLineDialog(
                lineCount: 42,
                currentLine: 1,
              ),
            ),
          ),
        ),
      );
      await tester.enterText(find.byType(TextFormField), '43');
      await tester.tap(find.byType(FilledButton));
      await tester.pumpAndSettle();
      expect(find.text('Enter a line between 1 and 42'), findsOneWidget);
      language.value = const Locale('ja');
      await tester.pumpAndSettle();
      expect(find.text('1 から 42 までの行番号を入力してください'), findsOneWidget);
      expect(find.text('43'), findsOneWidget);
      await tester.enterText(find.byType(TextFormField), '42');
      await tester.pumpAndSettle();
      expect(find.text('1 から 42 までの行番号を入力してください'), findsNothing);
    },
  );

  test('configured tab stops and block indent respect 1 through 8 spaces', () {
    for (var size = 1; size <= 8; size++) {
      const caret = TextEditingValue(
        text: '\t😀x',
        selection: TextSelection.collapsed(offset: 3),
      );
      expect(
        indentMobileWorkspaceDraft(caret, outdent: false, tabSize: size)!.text,
        '\t😀${' ' * (size - 1 % size)}x',
      );
      const block = TextEditingValue(
        text: 'a\r\nb',
        selection: TextSelection(baseOffset: 0, extentOffset: 4),
      );
      final changed = indentMobileWorkspaceDraft(
        block,
        outdent: false,
        tabSize: size,
      )!;
      expect(changed.text, '${' ' * size}a\r\n${' ' * size}b');
      expect(
        indentMobileWorkspaceDraft(changed, outdent: true, tabSize: size)!.text,
        block.text,
      );
    }
  });

  test('logical line navigation preserves CRLF, emoji and trailing line', () {
    final index = MobileWorkspaceLineIndex('a\r\n😀\n');
    expect(mobileWorkspaceLineOffset(index, 1), 0);
    expect(mobileWorkspaceLineOffset(index, 2), 3);
    expect(mobileWorkspaceLineOffset(index, 3), 6);
    expect(mobileWorkspaceLineOffset(index, 0), isNull);
    expect(mobileWorkspaceLineOffset(index, 4), isNull);
  });

  test('block indentation preserves reverse selection and CRLF', () {
    const original = TextEditingValue(
      text: '😀a\r\n\tb\r\nlast',
      selection: TextSelection(baseOffset: 9, extentOffset: 0),
    );
    final indented = indentMobileWorkspaceDraft(original, outdent: false)!;
    expect(indented.text, '    😀a\r\n    \tb\r\nlast');
    expect(
      indented.selection,
      const TextSelection(baseOffset: 17, extentOffset: 4),
    );
    final restored = indentMobileWorkspaceDraft(indented, outdent: true)!;
    expect(restored.text, original.text);
    expect(restored.selection, original.selection);
  });

  test('caret indentation reaches next tab stop and outdent removes only leading whitespace', () {
    const original = TextEditingValue(
      text: '\t😀x',
      selection: TextSelection.collapsed(offset: 3),
    );
    final indented = indentMobileWorkspaceDraft(original, outdent: false)!;
    expect(indented.text, '\t😀   x');
    expect(indented.selection.extentOffset, 6);
    final outdented = indentMobileWorkspaceDraft(indented, outdent: true)!;
    expect(outdented.text, '😀   x');
    expect(outdented.selection.extentOffset, 5);
    expect(
      indentMobileWorkspaceDraft(
        const TextEditingValue(
          text: 'abc',
          selection: TextSelection.collapsed(offset: 2),
        ),
        outdent: true,
      ),
      isNull,
    );
  });

  test(
    'indent rejects active composition, broken boundaries and oversized output',
    () {
      const composing = TextEditingValue(
        text: '注音',
        selection: TextSelection.collapsed(offset: 2),
        composing: TextRange(start: 0, end: 2),
      );
      expect(indentMobileWorkspaceDraft(composing, outdent: false), isNull);
      for (final text in ['😀', '\r\n']) {
        expect(
          indentMobileWorkspaceDraft(
            TextEditingValue(
              text: text,
              selection: const TextSelection.collapsed(offset: 1),
            ),
            outdent: false,
          ),
          isNull,
        );
      }
      expect(
        () => indentMobileWorkspaceDraft(
          const TextEditingValue(
            text: '😀',
            selection: TextSelection.collapsed(offset: 0),
          ),
          outdent: false,
          maxBytes: 7,
        ),
        throwsFormatException,
      );
    },
  );

  final fieldFinder = find.byKey(const ValueKey('workspace-text-editor'));
  TextField field(WidgetTester tester) => tester.widget<TextField>(fieldFinder);
  TextEditingController draft(WidgetTester tester) => field(tester).controller!;

  Future<void> openEditor(WidgetTester tester, String text) async {
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          mobileEditorTabSizeRepositoryProvider.overrideWithValue(
            _MemoryTabSize(),
          ),
        ],
        child: MaterialApp(
          home: WorkspaceTextEditorScreen(
            hostId: 'host',
            workspaceId: 'workspace',
            relativePath: 'src/file.txt',
            originalText: text,
            originalSha256: 'original-hash',
          ),
        ),
      ),
    );
    // Flutter's single undo stack groups nearby changes on a short throttle.
    await tester.pump(const Duration(milliseconds: 600));
  }

  testWidgets('locale switch preserves dirty editor draft and selection', (
    tester,
  ) async {
    final locale = ValueNotifier<Locale>(const Locale('en'));
    addTearDown(locale.dispose);
    const editor = WorkspaceTextEditorScreen(
      hostId: 'host',
      workspaceId: 'workspace',
      relativePath: 'src/file.txt',
      originalText: 'before',
      originalSha256: 'original-hash',
    );
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          mobileEditorTabSizeRepositoryProvider.overrideWithValue(
            _MemoryTabSize(),
          ),
        ],
        child: ValueListenableBuilder<Locale>(
          valueListenable: locale,
          builder: (_, language, _) => MaterialApp(
            locale: language,
            supportedLocales: mobileSupportedLocales,
            localizationsDelegates: GlobalMaterialLocalizations.delegates,
            home: editor,
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.enterText(fieldFinder, 'after {path}');
    await tester.pump(const Duration(milliseconds: 600));
    final controller = draft(tester);
    controller.selection = const TextSelection.collapsed(offset: 5);
    await tester.pump();
    locale.value = const Locale('zh', 'TW');
    await tester.pumpAndSettle();
    expect(find.text('編輯 src/file.txt'), findsOneWidget);
    expect(find.byTooltip('儲存檔案'), findsOneWidget);
    expect(find.text('未儲存異動 · 已啟用衝突保護'), findsOneWidget);
    expect(draft(tester), same(controller));
    expect(controller.text, 'after {path}');
    expect(controller.selection.extentOffset, 5);
    locale.value = const Locale('ja', 'JP');
    await tester.pumpAndSettle();
    expect(find.text('src/file.txt を編集'), findsOneWidget);
    expect(find.byTooltip('ファイルを保存'), findsOneWidget);
    expect(controller.text, 'after {path}');
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox());
  });

  Future<void> command(WidgetTester tester, String label) async {
    final button = find.byTooltip(label);
    await tester.ensureVisible(button);
    await tester.tap(button);
    await tester.pumpAndSettle();
  }

  testWidgets(
    'Go to line validates bounds and reveals a distant logical line',
    (tester) async {
      final text = List.generate(200, (i) => 'Line ${i + 1}').join('\r\n');
      await openEditor(tester, text);
      await command(tester, 'Go to line');
      await tester.enterText(find.byType(TextFormField), '201');
      await tester.tap(find.widgetWithText(FilledButton, 'Go'));
      await tester.pumpAndSettle();
      expect(find.text('Enter a line between 1 and 200'), findsOneWidget);
      await tester.enterText(find.byType(TextFormField), '180');
      await tester.tap(find.widgetWithText(FilledButton, 'Go'));
      await tester.pumpAndSettle();
      final expected = text.indexOf('Line 180');
      expect(draft(tester).selection.extentOffset, expected);
      expect(field(tester).scrollController!.offset, greaterThan(0));
      expect(draft(tester).text, text);
      expect(find.text('Ln 180, Col 1 · 200 lines'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'toolbar undo and redo share editor history for an indentation edit',
    (tester) async {
      await openEditor(tester, 'abc\nxyz');
      await tester.showKeyboard(fieldFinder);
      draft(tester).selection = const TextSelection(
        baseOffset: 0,
        extentOffset: 7,
      );
      await tester.pump(const Duration(milliseconds: 600));
      await command(tester, 'Indent');
      expect(draft(tester).text, '    abc\n    xyz');
      await tester.pump(const Duration(milliseconds: 600));
      await command(tester, 'Undo');
      expect(draft(tester).text, 'abc\nxyz');
      await command(tester, 'Redo');
      expect(draft(tester).text, '    abc\n    xyz');
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'native typing and Replace All are undoable through the same toolbar',
    (tester) async {
      await openEditor(tester, 'foo foo');
      await tester.enterText(fieldFinder, 'foo foo foo');
      await tester.pump(const Duration(milliseconds: 600));
      await command(tester, 'Undo');
      expect(draft(tester).text, 'foo foo');
      await command(tester, 'Redo');
      expect(draft(tester).text, 'foo foo foo');
      await tester.tap(find.byTooltip('Find and replace'));
      await tester.pumpAndSettle();
      await tester.enterText(
        find.descendant(
          of: find.byType(AleraSearchField),
          matching: find.byType(EditableText),
        ),
        'foo',
      );
      await tester.enterText(
        find.byKey(const ValueKey('editor-replacement')),
        'bar',
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Replace all'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Replace all'));
      await tester.pumpAndSettle();
      await tester.pump(const Duration(milliseconds: 600));
      expect(draft(tester).text, 'bar bar bar');
      await command(tester, 'Undo');
      expect(draft(tester).text, 'foo foo foo');
      await command(tester, 'Redo');
      expect(draft(tester).text, 'bar bar bar');
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('hardware Tab and Shift-Tab edit only the focused draft', (
    tester,
  ) async {
    await openEditor(tester, 'abc');
    await tester.showKeyboard(fieldFinder);
    draft(tester).selection = const TextSelection.collapsed(offset: 0);
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.pump();
    expect(draft(tester).text, '    abc');
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.pump();
    expect(draft(tester).text, 'abc');
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyF);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    expect(find.byType(AleraSearchField), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'live tab size applies to toolbar and hardware keys without replacing the draft',
    (tester) async {
      await openEditor(tester, 'abc');
      final container = ProviderScope.containerOf(tester.element(fieldFinder));
      await tester.runAsync(
        () => container
            .read(mobileEditorTabSizeControllerProvider.notifier)
            .save(2),
      );
      await tester.pumpAndSettle();
      await tester.showKeyboard(fieldFinder);
      draft(tester).selection = const TextSelection.collapsed(offset: 0);
      await command(tester, 'Indent');
      expect(draft(tester).text, '  abc');
      await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
      await tester.pump();
      expect(draft(tester).text, 'abc');
      await tester.runAsync(
        () => container
            .read(mobileEditorTabSizeControllerProvider.notifier)
            .save(8),
      );
      await tester.pumpAndSettle();
      draft(tester).selection = const TextSelection.collapsed(offset: 0);
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pump();
      expect(draft(tester).text, '        abc');
      expect(tester.takeException(), isNull);
    },
  );
}

class _MemoryTabSize implements MobileEditorTabSizeRepository {
  int value = 4;
  @override
  Future<int> load() async => value;
  @override
  Future<void> save(int value) async => this.value = value;
}
