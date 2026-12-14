import 'dart:async';

import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_syntax.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_workspace_code_field.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_workspace_syntax_controller.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_text_editor_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('syntax tokens can cross a real background isolate', () async {
    const text = 'def greet():\n    return "你好"\n';
    final tokens = await compute(highlightMobileWorkspaceSyntax, (
      text: text,
      language: 'python',
    ));
    expect(
      tokens.any(
        (token) =>
            token.kind == MobileSyntaxKind.keyword &&
            text.substring(token.start, token.end).contains('def'),
      ),
      isTrue,
    );
    expect(
      tokens.any(
        (token) =>
            token.kind == MobileSyntaxKind.string &&
            text.substring(token.start, token.end).contains('你好'),
      ),
      isTrue,
    );
  });

  test('Classic grammar resolves common names and preserves token ranges', () {
    expect(mobileWorkspaceSyntaxLanguage(r'C:\src\MAIN.RS'), 'rust');
    expect(mobileWorkspaceSyntaxLanguage('src/main.dart'), 'dart');
    expect(mobileWorkspaceSyntaxLanguage('Dockerfile'), 'dockerfile');
    expect(mobileWorkspaceSyntaxLanguage('readme.txt'), isNull);
    const text =
        'fn main() {\r\n  // 😀 comment\r\n  let n = 42;\r\n  let s = "中文";\r\n}\r\n';
    final tokens = highlightMobileWorkspaceSyntax((
      text: text,
      language: 'rust',
    ));
    expect(tokens, isNotEmpty);
    final strings = tokens
        .map((token) => text.substring(token.start, token.end))
        .toList();
    expect(strings, contains('fn'));
    expect(strings, contains('42'));
    expect(
      tokens.any(
        (token) =>
            token.kind == MobileSyntaxKind.comment &&
            text.substring(token.start, token.end).contains('😀 comment'),
      ),
      isTrue,
    );
    expect(
      tokens.any(
        (token) =>
            token.kind == MobileSyntaxKind.string &&
            text.substring(token.start, token.end).contains('中文'),
      ),
      isTrue,
    );
    var end = 0;
    for (final token in tokens) {
      expect(token.start, greaterThanOrEqualTo(end));
      expect(token.end, lessThanOrEqualTo(text.length));
      end = token.end;
    }
    expect(mobileWorkspaceSyntaxFits('x' * 4097), isFalse);
    expect(mobileWorkspaceSyntaxFits('x\n' * 32769), isFalse);
    expect(
      highlightMobileWorkspaceSyntax((text: 'x' * 4097, language: 'rust')),
      isEmpty,
    );
  });

  test('logical line index preserves empty lines, CRLF and UTF-16 offsets', () {
    final index = MobileWorkspaceLineIndex('a\r\n😀\n\n');
    expect(index.starts, [0, 3, 6, 7]);
    expect(index.lineAt(4), 1);
    expect(index.lineAt(7), 3);
    expect(index.lineAt(-1), 0);
    expect(index.lineAt(999), 3);
    expect(MobileWorkspaceLineIndex('').starts, [0]);
  });

  test(
    'visible line search skips wrap continuation rows and distant lines',
    () {
      final index = MobileWorkspaceLineIndex('x\n' * 10000);
      var calls = 0;
      final visible = visibleMobileEditorLines(
        index,
        (offset) {
          calls++;
          return (offset ~/ 2) * 20.0 - 100000;
        },
        top: 0,
        bottom: 100,
        halfLineHeight: 10,
      );
      expect(visible.map((line) => line.line), [
        5001,
        5002,
        5003,
        5004,
        5005,
        5006,
      ]);
      expect(calls, lessThan(30));
      final wrapped = visibleMobileEditorLines(
        MobileWorkspaceLineIndex('abc\nnext\nend'),
        (offset) => switch (offset) {
          0 => 10,
          4 => 90,
          _ => 110,
        },
        top: 25,
        bottom: 80,
        halfLineHeight: 5,
      );
      expect(wrapped, isEmpty);
    },
  );

  testWidgets('stale syntax workers cannot alter draft or IME composition', (
    tester,
  ) async {
    final jobs = <Completer<List<MobileSyntaxToken>>>[];
    final requests = <MobileSyntaxRequest>[];
    final controller = MobileWorkspaceSyntaxController(
      path: 'main.dart',
      text: 'old',
      debounce: const Duration(milliseconds: 10),
      worker: (request) {
        requests.add(request);
        final job = Completer<List<MobileSyntaxToken>>();
        jobs.add(job);
        return job.future;
      },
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
    await tester.pump(const Duration(milliseconds: 20));
    expect(requests.single.text, 'old');
    controller.value = const TextEditingValue(
      text: 'new😀',
      selection: TextSelection.collapsed(offset: 3),
      composing: TextRange(start: 0, end: 3),
    );
    await tester.pump(const Duration(milliseconds: 20));
    expect(requests.length, 1);
    jobs[0].complete([
      (start: 0, end: 3, kind: MobileSyntaxKind.keyword, scope: 'keyword'),
    ]);
    await tester.pump();
    expect(requests.last.text, 'new😀');
    expect(
      controller
          .buildTextSpan(context: context, withComposing: false)
          .toPlainText(),
      'new😀',
    );
    jobs[1].complete([
      (start: 0, end: 3, kind: MobileSyntaxKind.string, scope: 'string'),
    ]);
    await tester.pump();
    final value = controller.value;
    final span = controller.buildTextSpan(
      context: context,
      withComposing: false,
    );
    expect(span.toPlainText(), 'new😀');
    expect(span.children!.first.style?.color, isNotNull);
    expect(
      controller
          .buildTextSpan(context: context, withComposing: true)
          .toPlainText(),
      'new😀',
    );
    expect(controller.value, value);
    controller.highlightEnabled = false;
    expect(
      controller.buildTextSpan(context: context, withComposing: false).children,
      isNull,
    );
    expect(controller.value, value);
  });

  testWidgets('gutter follows actual wrapped editor layout, cursor and scroll', (
    tester,
  ) async {
    final controller = MobileWorkspaceSyntaxController(
      path: 'demo.txt',
      text:
          '${'a very long line ' * 20}\n${List.generate(80, (i) => 'line $i').join('\n')}',
    );
    final focus = FocusNode();
    addTearDown(controller.dispose);
    addTearDown(focus.dispose);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 250,
            height: 250,
            child: MobileWorkspaceCodeField(
              controller: controller,
              focusNode: focus,
              readOnly: false,
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final gutter = find.byWidgetPredicate(
      (widget) =>
          widget is CustomPaint && widget.painter is MobileEditorGutterPainter,
    );
    expect(gutter, findsOneWidget);
    List<MobileEditorLinePosition> visible() {
      final painter =
          tester.widget<CustomPaint>(gutter).painter!
              as MobileEditorGutterPainter;
      return painter.visibleLines(tester.getSize(gutter));
    }

    final first = visible();
    expect(first.first.line, 1);
    final editable = tester
        .state<EditableTextState>(find.byType(EditableText))
        .renderEditable;
    final second = editable.getLocalRectForCaret(
      TextPosition(offset: controller.lineIndex.starts[1]),
    );
    final beginning = editable.getLocalRectForCaret(
      const TextPosition(offset: 0),
    );
    expect(
      second.top - beginning.top,
      greaterThan(editable.preferredLineHeight),
    );
    final field = tester.widget<TextField>(
      find.byKey(const ValueKey('workspace-text-editor')),
    );
    final scroll = field.scrollController!;
    scroll.jumpTo(scroll.position.maxScrollExtent);
    await tester.pumpAndSettle();
    final last = visible();
    expect(last.first.line, greaterThan(1));
    expect(last.last.line, controller.lineIndex.starts.length);
    expect(tester.takeException(), isNull);
  });

  testWidgets('editor status tracks caret without editing the draft', (
    tester,
  ) async {
    await tester.pumpWidget(
      const ProviderScope(
        child: MaterialApp(
          home: WorkspaceTextEditorScreen(
            hostId: 'host',
            workspaceId: 'workspace',
            relativePath: 'demo.txt',
            originalText: 'one\n😀two\n',
            originalSha256: 'original',
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final field = tester.widget<TextField>(
      find.byKey(const ValueKey('workspace-text-editor')),
    );
    field.controller!.selection = const TextSelection.collapsed(offset: 6);
    await tester.pump();
    expect(find.text('Ln 2, Col 3 · 3 lines'), findsOneWidget);
    expect(
      tester
          .widget<IconButton>(
            find.byWidgetPredicate(
              (widget) => widget is IconButton && widget.tooltip == 'Save file',
            ),
          )
          .onPressed,
      isNull,
    );
    expect(tester.takeException(), isNull);
  });
}
