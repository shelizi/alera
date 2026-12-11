import 'package:alera_management_ui/src/management_markdown.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

Widget view(String source, {Brightness brightness = Brightness.dark}) =>
    MaterialApp(
      theme: ThemeData(brightness: brightness),
      home: Scaffold(
        body: SingleChildScrollView(child: ManagementMarkdown(source: source)),
      ),
    );

String displayed(WidgetTester tester) => tester
    .widgetList<SelectableText>(find.byType(SelectableText))
    .map((w) => w.data ?? w.textSpan?.toPlainText() ?? '')
    .join('\n');

void main() {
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
