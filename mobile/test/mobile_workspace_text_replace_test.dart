import 'package:alera_mobile/src/app/localization/mobile_locale.dart';
import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:alera_mobile/src/design_system/forms/alera_search_field.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_replace.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_text_editor_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('replace one literal match by original UTF-16 offsets', () {
    const text = '😀a.b\r\nA.B\nabc';
    final result = replaceMobileWorkspaceText(
      text,
      'a.b',
      r'$1\path',
      matchIndex: 1,
    );
    expect(
      result.text,
      '😀a.b\r\n'
      r'$1\path'
      '\nabc',
    );
    expect(result.count, 1);
    expect(
      result.text.substring(0, result.caretOffset),
      '😀a.b\r\n'
      r'$1\path',
    );
    expect(
      replaceMobileWorkspaceText(text, 'a.b', '', caseSensitive: true).text,
      '😀\r\nA.B\nabc',
    );
  });

  test(
    'replace all uses original non-overlapping matches without cascading',
    () {
      final result = replaceMobileWorkspaceText('aa aa\nAa', 'aa', 'aaa');
      expect(result.text, 'aaa aaa\naaa');
      expect(result.count, 3);
      expect(result.caretOffset, result.text.length);
      expect(replaceMobileWorkspaceText('abc', 'missing', '').count, 0);
    },
  );

  test('enforces UTF-8 size and refuses partial Replace All', () {
    expect(
      () => replaceMobileWorkspaceText('😀a😀', 'a', 'é', maxBytes: 9),
      throwsFormatException,
    );
    expect(
      replaceMobileWorkspaceText('😀a😀', 'a', 'é', maxBytes: 10).text,
      '😀é😀',
    );
    final dense = List.filled(5001, 'x').join();
    expect(
      () => replaceMobileWorkspaceText(dense, 'x', 'y'),
      throwsFormatException,
    );
    expect(
      replaceMobileWorkspaceText(dense, 'x', 'y', matchIndex: 4999).text[4999],
      'y',
    );
    expect(
      () => replaceMobileWorkspaceText('x', 'x', 'y', matchIndex: 1),
      throwsFormatException,
    );
  });

  Future<void> openEditor(
    WidgetTester tester,
    String text, {
    ValueNotifier<Locale>? locale,
  }) async {
    await tester.pumpWidget(
      ProviderScope(
        child: ValueListenableBuilder<Locale>(
          valueListenable: locale ?? const AlwaysStoppedAnimation(Locale('en')),
          builder: (_, language, _) => MaterialApp(
            locale: language,
            supportedLocales: mobileSupportedLocales,
            localizationsDelegates: GlobalMaterialLocalizations.delegates,
            home: WorkspaceTextEditorScreen(
              hostId: 'host',
              workspaceId: 'workspace',
              relativePath: 'src/file.txt',
              originalText: text,
              originalSha256: 'original-hash',
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.byTooltip('Find and replace'));
    await tester.pumpAndSettle();
  }

  TextEditingController draft(WidgetTester tester) => tester
      .widget<TextField>(find.byKey(const ValueKey('workspace-text-editor')))
      .controller!;

  Finder getSearch() => find.descendant(
    of: find.byType(AleraSearchField),
    matching: find.byType(EditableText),
  );

  testWidgets(
    'find and replace works locally and preserves Save confirmation',
    (tester) async {
      await openEditor(tester, 'Foo\nfoo\nFOO');
      await tester.enterText(getSearch(), 'foo');
      await tester.pumpAndSettle();
      expect(find.text('1 / 3 · Line 1'), findsOneWidget);
      expect(
        draft(tester).selection,
        const TextSelection(baseOffset: 0, extentOffset: 3),
      );
      await tester.tap(find.byTooltip('Next draft match'));
      await tester.pumpAndSettle();
      expect(
        draft(tester).selection,
        const TextSelection(baseOffset: 4, extentOffset: 7),
      );
      await tester.tap(find.byTooltip('Match case'));
      await tester.pumpAndSettle();
      expect(find.text('1 / 1 · Line 2'), findsOneWidget);
      await tester.enterText(
        find.byKey(const ValueKey('editor-replacement')),
        'bar',
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Replace'));
      await tester.pumpAndSettle();
      expect(draft(tester).text, 'Foo\nbar\nFOO');
      expect(find.text('No matches'), findsOneWidget);
      await tester.tap(find.byTooltip('Match case'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Replace all'));
      await tester.pumpAndSettle();
      expect(find.text('Replace all matches?'), findsOneWidget);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(draft(tester).text, 'Foo\nbar\nFOO');
      await tester.tap(find.text('Replace all'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Replace all'));
      await tester.pumpAndSettle();
      expect(draft(tester).text, 'bar\nbar\nbar');
      await tester.tap(find.byTooltip('Close find and replace'));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Save file'));
      await tester.pumpAndSettle();
      expect(find.text('Save changes to host?'), findsOneWidget);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(draft(tester).text, 'bar\nbar\nbar');
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('Replace All refuses a draft changed while confirming', (
    tester,
  ) async {
    final locale = ValueNotifier(const Locale('en'));
    addTearDown(locale.dispose);
    await openEditor(tester, 'x x', locale: locale);
    await tester.enterText(getSearch(), 'x');
    await tester.enterText(
      find.byKey(const ValueKey('editor-replacement')),
      'z',
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Replace all'));
    await tester.pumpAndSettle();
    draft(tester).text = 'x newer';
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, 'Replace all'));
    await tester.pumpAndSettle();
    expect(draft(tester).text, 'x newer');
    for (final language in mobileSupportedLocales) {
      locale.value = language;
      await tester.pump();
      expect(
        find.text(
          translateMobile(
            language,
            'The draft or search changed. Review the matches again.',
          ),
        ),
        findsOneWidget,
      );
      expect(draft(tester).text, 'x newer');
    }
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'large match sets disable Replace all and layout survives keyboard',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(390, 360));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      await openEditor(tester, List.filled(5001, 'x').join());
      await tester.enterText(getSearch(), 'x');
      await tester.pumpAndSettle();
      final button = tester.widget<TextButton>(
        find.widgetWithText(TextButton, 'Replace all'),
      );
      expect(button.onPressed, isNull);
      expect(
        find.text(
          'More than 5,000 matches. Refine the search for Replace all.',
        ),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
    },
  );
}
