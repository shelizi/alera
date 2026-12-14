import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_occurrences.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_syntax.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_workspace_syntax_controller.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_text_editor_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

List<MobileOccurrenceRange> occurrences(
  String text,
  int start,
  int end, {
  int cap = maxMobileSelectionOccurrences,
}) => mobileWorkspaceSelectedOccurrences(
  TextEditingValue(
    text: text,
    selection: TextSelection(baseOffset: start, extentOffset: end),
  ),
  MobileWorkspaceLineIndex(text),
  maxMatches: cap,
);

void main() {
  test('whole identifiers respect Unicode, dollar, underscore and case', () {
    const text = 'foo foo2 _foo \$foo Foo foo\r\n𐐀foo foo𐐀 foo';
    final expected = [text.indexOf('foo\r'), text.lastIndexOf('foo')];
    expect(occurrences(text, 0, 3).map((r) => r.start), expected);
    final partial = text.indexOf('foo2');
    expect(occurrences(text, partial, partial + 3), isEmpty);
    const unicode = '中文 中文2 𐐀中文 中文𐐀 中文';
    expect(occurrences(unicode, 2, 0), [
      (start: unicode.lastIndexOf('中文'), end: unicode.length),
    ]);
  });

  test(
    'selected phrases use literal UTF-16 offsets and preserve line boundaries',
    () {
      const text = '😀.x a\r\n😀.x a\n😀.x A\n😀.x a';
      final matches = occurrences(text, 0, 6);
      expect(matches.map((range) => text.substring(range.start, range.end)), [
        '😀.x a',
        '😀.x a',
      ]);
      expect(matches.first.start, text.indexOf('😀', 2));
      expect(occurrences(text, 1, 4), isEmpty);
      expect(occurrences(text, 4, 10), isEmpty);
      expect(occurrences('= = =', 0, 1), isEmpty);
      expect(occurrences('   \n   ', 0, 3), isEmpty);
      expect(occurrences(text, -1, 2), isEmpty);
      expect(occurrences(text, 0, text.length + 1), isEmpty);
    },
  );

  test('large documents scan only nearby logical lines and cap matches', () {
    final lines = List.generate(1000, (_) => 'foo ${'x' * 80}');
    final text = lines.join('\n');
    final index = MobileWorkspaceLineIndex(text);
    final offset = index.starts[500];
    final matches = occurrences(text, offset, offset + 3);
    expect(matches.length, 320);
    expect(matches.first.start, index.starts[340]);
    expect(matches.last.start, index.starts[660]);
    final dense = 'foo ' * 600;
    expect(occurrences(dense, 0, 3).length, 400);
    expect(occurrences(dense, 0, 3, cap: 999).length, 400);
    expect(occurrences(dense, 0, 3, cap: 3).length, 3);
    expect(occurrences(dense, 0, 3, cap: 0), isEmpty);
    final long = 'foo\n${'foo ' * 5000}\nfoo';
    expect(occurrences(long, 0, 3), [
      (start: long.length - 3, end: long.length),
    ]);
    expect(occurrences(long, 4, 7), isEmpty);
  });

  testWidgets('debounced highlights retain syntax and clear on edit or IME', (
    tester,
  ) async {
    const text = 'foo foo bar bar';
    final controller = MobileWorkspaceSyntaxController(
      path: 'main.rs',
      text: text,
      worker: (_) async => [
        (start: 4, end: 6, kind: MobileSyntaxKind.keyword, scope: 'keyword'),
        (start: 6, end: 7, kind: MobileSyntaxKind.name, scope: 'title'),
      ],
      debounce: const Duration(milliseconds: 1),
    );
    addTearDown(controller.dispose);
    late BuildContext context;
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (value) {
            context = value;
            return const SizedBox();
          },
        ),
      ),
    );
    await tester.pump(const Duration(milliseconds: 5));
    controller.selection = const TextSelection(baseOffset: 0, extentOffset: 3);
    await tester.pump(const Duration(milliseconds: 119));
    expect(controller.selectionOccurrences, isEmpty);
    await tester.pump(const Duration(milliseconds: 1));
    expect(controller.selectionOccurrences, [(start: 4, end: 7)]);
    final value = controller.value;
    TextSpan span() =>
        controller.buildTextSpan(context: context, withComposing: true);
    final highlighted = span().children!
        .cast<TextSpan>()
        .where((span) => span.style?.backgroundColor != null)
        .toList();
    expect(highlighted.map((span) => span.text), ['fo', 'o']);
    expect(highlighted.every((span) => span.style?.color != null), isTrue);
    expect(span().toPlainText(), text);
    expect(controller.value, value);
    controller.highlightEnabled = false;
    expect(
      span().children!
          .cast<TextSpan>()
          .where((span) => span.style?.backgroundColor != null)
          .single
          .text,
      'foo',
    );
    expect(controller.value, value);

    // A drag changes selection again before the timer runs.
    controller.selection = const TextSelection(baseOffset: 8, extentOffset: 11);
    expect(controller.selectionOccurrences, isEmpty);
    await tester.pump(const Duration(milliseconds: 70));
    controller.selection = const TextSelection(baseOffset: 0, extentOffset: 3);
    await tester.pump(const Duration(milliseconds: 70));
    expect(controller.selectionOccurrences, isEmpty);
    await tester.pump(const Duration(milliseconds: 50));
    expect(controller.selectionOccurrences, [(start: 4, end: 7)]);

    controller.value = value.copyWith(
      composing: const TextRange(start: 0, end: 3),
    );
    expect(controller.selectionOccurrences, isEmpty);
    await tester.pump(const Duration(milliseconds: 150));
    expect(controller.selectionOccurrences, isEmpty);
    expect(controller.value.composing, const TextRange(start: 0, end: 3));
    controller.value = value.copyWith(composing: TextRange.empty);
    await tester.pump(const Duration(milliseconds: 120));
    expect(controller.selectionOccurrences, isNotEmpty);
    controller.text = 'foo other';
    expect(controller.selectionOccurrences, isEmpty);
    await tester.pump(const Duration(milliseconds: 150));
    expect(controller.selectionOccurrences, isEmpty);
  });

  testWidgets(
    'editor occurrence highlights do not change the draft or Find query',
    (tester) async {
      const text = 'foo foo foo';
      await tester.pumpWidget(
        const ProviderScope(
          child: MaterialApp(
            home: WorkspaceTextEditorScreen(
              hostId: 'host',
              workspaceId: 'workspace',
              relativePath: 'demo.txt',
              originalText: text,
              originalSha256: 'original',
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final field = tester.widget<TextField>(
        find.byKey(const ValueKey('workspace-text-editor')),
      );
      final controller = field.controller! as MobileWorkspaceSyntaxController;
      controller.selection = const TextSelection(
        baseOffset: 0,
        extentOffset: 3,
      );
      await tester.pump(const Duration(milliseconds: 120));
      expect(controller.selectionOccurrences.length, 2);
      await tester.tap(find.byTooltip('Find and replace'));
      await tester.pumpAndSettle();
      expect(controller.selectionOccurrences, isEmpty);
      final findField = find.byWidgetPredicate(
        (widget) =>
            widget is TextField &&
            widget.decoration?.hintText == 'Find in draft',
      );
      expect(tester.widget<TextField>(findField).controller!.text, isEmpty);
      await tester.enterText(findField, 'foo');
      await tester.pumpAndSettle();
      expect(controller.selectionOccurrences, isEmpty);
      await tester.tap(find.byTooltip('Close find and replace'));
      await tester.pumpAndSettle();
      await tester.pump(const Duration(milliseconds: 120));
      expect(controller.selectionOccurrences.length, 2);
      expect(controller.text, text);
      final save = find.byWidgetPredicate(
        (widget) => widget is IconButton && widget.tooltip == 'Save file',
      );
      expect(tester.widget<IconButton>(save).onPressed, isNull);
      expect(tester.takeException(), isNull);
    },
  );
}
