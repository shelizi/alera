import 'package:alera_management_ui/src/management_markdown.dart';
import 'package:alera_management_ui/src/management_code_highlight.dart';
import 'package:alera_management_ui/src/management_message_links.dart';
import 'package:alera_management_ui/src/management_web_links.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

Widget view(String source, {Brightness brightness = Brightness.dark}) =>
    MaterialApp(
      theme: ThemeData(brightness: brightness),
      home: Scaffold(
        body: SingleChildScrollView(child: ManagementMarkdown(source: source)),
      ),
    );

String displayed(WidgetTester tester) => tester
    .widgetList<Text>(find.byType(Text))
    .map((w) => w.data ?? w.textSpan?.toPlainText() ?? '')
    .join('\n');

/// The words of code blocks, which scroll sideways.
final codes = find.descendant(
  of: find.byWidgetPredicate(
    (widget) =>
        widget is SingleChildScrollView &&
        widget.scrollDirection == Axis.horizontal,
  ),
  matching: find.byType(Text),
);

void main() {
  testWidgets('only a link to a message can be opened', (tester) async {
    const source =
        'See [the **plan**](alera-message:0a-1), [docs](https://example.com) '
        'and [this](alera-message:../x).';
    await tester.pumpWidget(view(source));
    // Without a group chat the words are all there is.
    expect(displayed(tester), startsWith('See the plan, docs (https://'));

    final opened = <String>[];
    await tester.pumpWidget(
      ManagementMessageLinks(onOpen: opened.add, child: view(source)),
    );
    expect(displayed(tester), startsWith('See the plan, docs (https://'));
    await tester.tapOnText(find.textRange.ofSubstring('the plan'));
    await tester.tapOnText(find.textRange.ofSubstring('docs'));
    await tester.tapOnText(find.textRange.ofSubstring('this'));
    expect(opened, ['0a-1']);
  });

  testWidgets('a web page opens only where the app offers it', (tester) async {
    const source =
        'See [the **docs**](https://example.com/a), [mail](mailto:a@b.test) '
        'and [bank](https://bank.test@evil.test/).';
    await tester.pumpWidget(view(source));
    final words = displayed(tester);

    final opened = <String>[];
    await tester.pumpWidget(
      ManagementWebLinks(
        onOpen: (address, _) => opened.add(address),
        child: view(source),
      ),
    );
    expect(displayed(tester), words);
    await tester.tapOnText(find.textRange.ofSubstring('the docs'));
    await tester.tapOnText(find.textRange.ofSubstring('mail').first);
    await tester.tapOnText(find.textRange.ofSubstring('bank').first);
    expect(opened, ['https://example.com/a']);
  });

  testWidgets('an address in Chinese words opens without their signs', (
    tester,
  ) async {
    const source =
        '網址：https://alera.test/a%20b?x=1。請看**https://alera.test/b**說明，'
        '（https://alera.test/c）\n\n'
        '| 頁面 |\n|---|\n| 在https://alera.test/d看 |\n\n'
        '`https://alera.test/code` ~~舊~~\n\n'
        '```\nhttps://alera.test/block\n```';
    final opened = <String>[];
    await tester.pumpWidget(
      ManagementWebLinks(
        onOpen: (address, _) => opened.add(address),
        child: view(source),
      ),
    );
    final words = displayed(tester);
    // Each address is shown once.
    expect(words, contains('網址：https://alera.test/a%20b?x=1。請看'));
    expect(words, contains('請看https://alera.test/b說明，'));
    expect(words, contains('（https://alera.test/c）'));
    expect(words, contains('在https://alera.test/d看'));
    expect(words, contains('舊'));
    expect(words, isNot(contains('~')));
    for (final part in ['/a%20b', '/b', '/c', '/d', '/code', '/block']) {
      await tester.tapOnText(
        find.textRange.ofSubstring('alera.test$part').first,
      );
    }
    expect(opened, [
      'https://alera.test/a%20b?x=1',
      'https://alera.test/b',
      'https://alera.test/c',
      'https://alera.test/d',
    ]);
  });

  testWidgets('a target is shown unless the words are the target', (
    tester,
  ) async {
    await tester.pumpWidget(
      view(
        '<https://alera.test/a> [https://alera.test/b](https://alera.test/b) '
        '[https://alera.test/中](https://alera.test/中) '
        '[https://good.test](https://evil.test)',
      ),
    );
    expect(
      displayed(tester),
      'https://alera.test/a https://alera.test/b https://alera.test/中 '
      'https://good.test (https://evil.test)',
    );
  });

  testWidgets('words that name another address open the real target', (
    tester,
  ) async {
    final opened = <String>[];
    await tester.pumpWidget(
      ManagementWebLinks(
        onOpen: (address, _) => opened.add(address),
        child: view('[https://good.test](https://evil.test)'),
      ),
    );
    await tester.tapOnText(find.textRange.ofSubstring('good.test'));
    expect(opened, ['https://evil.test']);
  });

  test('local grammars preserve text and reject unsupported or oversized fences', () {
    const raw =
        'fn main() {\n  let name = "你好 😀";\n  // comment\n  println!("{}", name);\n}';
    for (final brightness in Brightness.values) {
      final span = highlightManagementCode(raw, 'RS', brightness);
      expect(span, isNotNull);
      expect(span!.toPlainText(), raw);
      final colors = <Color>{};
      span.visitChildren((child) {
        if (child.style?.color case final color?) colors.add(color);
        return true;
      });
      expect(colors.length, greaterThan(1));
    }
    for (final language in ['', 'text', 'unsupported-agent-fence']) {
      expect(highlightManagementCode(raw, language, Brightness.dark), isNull);
    }
    expect(
      highlightManagementCode('x' * 1025, 'rust', Brightness.dark),
      isNull,
    );
    expect(
      highlightManagementCode('x\n' * 4097, 'rust', Brightness.dark),
      isNull,
    );
  });
  testWidgets(
    'highlighted code retains exact clipboard text through theme and streaming changes',
    (tester) async {
      String? clipboard;
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        (call) async {
          if (call.method == 'Clipboard.setData') {
            clipboard = (call.arguments as Map)['text'] as String?;
          }
          return null;
        },
      );
      addTearDown(
        () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
          SystemChannels.platform,
          null,
        ),
      );
      const code = 'let label = "你好 😀";\n';
      for (final brightness in Brightness.values) {
        await tester.pumpWidget(
          view('~~~rust\n${code}~~~', brightness: brightness),
        );
        await tester.pumpAndSettle();
        final text = tester.widget<Text>(codes);
        expect(text.textSpan, isNotNull);
        expect(text.textSpan!.toPlainText(), code.trimRight());
        await tester.tap(find.byTooltip('Copy code'));
        await tester.pumpAndSettle();
        expect(clipboard, code);
        expect(tester.takeException(), isNull);
      }
      await tester.pumpWidget(view('~~~unknown\n${code}~~~'));
      await tester.pumpAndSettle();
      expect(tester.widget<Text>(codes).data, code.trimRight());
      await tester.tap(find.byTooltip('Copy code'));
      await tester.pumpAndSettle();
      expect(clipboard, code);
    },
  );
  testWidgets('message highlighting budget leaves additional fences readable', (
    tester,
  ) async {
    final source = List.generate(
      10,
      (i) => '~~~rust\nlet n = $i;\n~~~',
    ).join('\n\n');
    await tester.pumpWidget(view(source));
    await tester.pumpAndSettle();
    final widgets = tester.widgetList<Text>(codes).toList();
    expect(widgets.length, 10);
    expect(widgets.where((w) => w.textSpan != null).length, 8);
    expect(displayed(tester), contains('let n = 9;'));
  });
  testWidgets(
    'Markdown structures and external references stay local and inert',
    (tester) async {
      tester.view.physicalSize = const Size(320, 1400);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      const source =
          '# Title\n\n**Bold** and *italic* and `inline`\n\n'
          '- **First** item\n- second item\n\n> Quote\n\n'
          '| A | B | C |\n| --- | --- | --- |\n| one | two | three |\n\n'
          '[link](https://example.test) ![alt](https://example.test/remote.png)\n\n'
          '<script>literal</script>';
      for (final brightness in Brightness.values) {
        await tester.pumpWidget(view(source, brightness: brightness));
        await tester.pumpAndSettle();
        final text = displayed(tester);
        expect(text, contains('Title'));
        expect(text, contains('Bold and italic and inline'));
        expect(text, contains('First item'));
        expect(text, contains('Quote'));
        expect(text, contains('link (https://example.test)'));
        expect(text, contains('[Image: alt]'));
        expect(text, isNot(contains('remote.png')));
        expect(find.byType(Image), findsNothing);
        expect(find.byType(Table), findsOneWidget);
        expect(tester.takeException(), isNull);
      }
    },
  );
  testWidgets('incomplete streamed fence updates without losing code', (
    tester,
  ) async {
    await tester.pumpWidget(view('~~~rust\nlet a = 1;'));
    await tester.pumpAndSettle();
    expect(find.text('rust'), findsOneWidget);
    expect(find.byTooltip('Copy code'), findsOneWidget);
    expect(displayed(tester), contains('let a = 1;'));
    await tester.pumpWidget(view('~~~rust\nlet a = 1;\nlet b = 2;\n~~~'));
    await tester.pumpAndSettle();
    expect(find.byTooltip('Copy code'), findsOneWidget);
    expect(displayed(tester), contains('let b = 2;'));
    expect(tester.takeException(), isNull);
  });
}
