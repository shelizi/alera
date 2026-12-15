import 'package:alera_mobile/src/app/localization/mobile_locale.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

Finder patchLine(String line) => find.byWidgetPredicate(
  (widget) => widget is Text && widget.textSpan?.toPlainText() == line,
);

Future<void> mountPatch(
  WidgetTester tester,
  String patch, {
  bool truncated = false,
}) async {
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: MobileGitPatchView(patch: patch, truncated: truncated),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('patch locale changes preserve original bytes and view filter', (
    tester,
  ) async {
    final locale = ValueNotifier<Locale>(const Locale('en'));
    addTearDown(locale.dispose);
    const patch = '@@ -1,2 +1,2 @@\n before\n-old\n+new';
    final view = MobileGitPatchView(patch: patch, truncated: false);
    await tester.pumpWidget(
      ValueListenableBuilder<Locale>(
        valueListenable: locale,
        builder: (_, language, _) => MaterialApp(
          locale: language,
          supportedLocales: mobileSupportedLocales,
          localizationsDelegates: GlobalMaterialLocalizations.delegates,
          home: Scaffold(body: view),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Changes only'));
    await tester.pumpAndSettle();
    for (final (language, label, copy) in [
      (const Locale('zh', 'TW'), '僅顯示異動', '複製 Patch'),
      (const Locale('zh', 'CN'), '仅显示变更', '复制 Patch'),
      (const Locale('ja', 'JP'), '変更のみ', 'パッチをコピー'),
    ]) {
      locale.value = language;
      await tester.pumpAndSettle();
      final chip = find.widgetWithText(FilterChip, label);
      expect(chip, findsOneWidget);
      expect(tester.widget<FilterChip>(chip).selected, isTrue);
      expect(find.byTooltip(copy), findsOneWidget);
      expect(patchLine('+new'), findsOneWidget);
      expect(patchLine('-old'), findsOneWidget);
    }
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('intraline styling excludes equal text between edits', (
    tester,
  ) async {
    await mountPatch(tester, '@@ -1 +1 @@\n-old KEEP 123\n+new KEEP 456');
    final added = tester.widget<Text>(patchLine('+new KEEP 456'));
    final children = (added.textSpan as TextSpan).children!.cast<TextSpan>();
    expect(
      children
          .where((span) => span.style?.backgroundColor != null)
          .map((span) => span.text),
      ['new', '456'],
    );
    expect(
      children
          .singleWhere((span) => span.text == ' KEEP ')
          .style
          ?.backgroundColor,
      isNull,
    );
  });

  testWidgets(
    'change navigation jumps to far blocks and keeps count in split/filtered layouts',
    (tester) async {
      final patch = [
        '@@ -1,1093 +1,1093 @@',
        '-first old',
        '+first new',
        for (var i = 0; i < 1000; i++) ' context $i',
        '-middle old',
        '+middle new',
        for (var i = 0; i < 90; i++) ' trailing $i',
        '-last old',
        '+last new',
      ].join('\n');
      await mountPatch(tester, patch);
      expect(find.text('Change 1/3'), findsOneWidget);
      expect(patchLine('+middle new'), findsNothing);
      await tester.tap(find.byTooltip('Next change'));
      await tester.pumpAndSettle();
      expect(find.text('Change 2/3'), findsOneWidget);
      expect(patchLine('+middle new'), findsOneWidget);
      await tester.tap(find.text('Side by side'));
      await tester.pumpAndSettle();
      expect(find.text('Change 2/3'), findsOneWidget);
      await tester.tap(find.text('Changes only'));
      await tester.pumpAndSettle();
      expect(find.text('Change 2/3'), findsOneWidget);
      await tester.tap(find.text('Change 2/3'));
      await tester.pumpAndSettle();
      expect(find.text('Go to change'), findsOneWidget);
      await tester.tap(find.textContaining('Change 3 ·'));
      await tester.pumpAndSettle();
      expect(find.text('Change 3/3'), findsOneWidget);
      expect(patchLine('+last new'), findsOneWidget);
      await tester.tap(find.byTooltip('Previous change'));
      await tester.pumpAndSettle();
      expect(find.text('Change 2/3'), findsOneWidget);
    },
  );

  testWidgets('patch is selectable and copy preserves exact original bytes', (
    tester,
  ) async {
    const patch = '@@ -1 +1 @@\r\n-before\r\n+after';
    String? copied;
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') {
        copied = (call.arguments as Map)['text'] as String;
      }
      return null;
    });
    addTearDown(
      () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
    );
    await mountPatch(tester, patch, truncated: true);
    expect(find.text('Patch truncated at 512 KiB.'), findsOneWidget);
    expect(find.byType(SelectionArea), findsOneWidget);
    expect(patchLine('-before'), findsOneWidget);
    expect(patchLine('+after'), findsOneWidget);
    await tester.tap(find.byTooltip('Copy patch'));
    await tester.pumpAndSettle();
    expect(copied, patch);
  });

  testWidgets('empty historical patch has an informative message', (
    tester,
  ) async {
    await mountPatch(tester, '');
    expect(find.text('No printable patch for this file.'), findsOneWidget);
  });

  testWidgets('intraline highlighting survives virtual rows', (tester) async {
    await mountPatch(tester, '@@ -1 +1 @@\n-const n = 123;\n+const n = 456;\n');
    final removed = tester.widget<Text>(patchLine('-const n = 123;'));
    final added = tester.widget<Text>(patchLine('+const n = 456;'));
    for (final (widget, change) in [(removed, '123'), (added, '456')]) {
      final span = widget.textSpan as TextSpan;
      final changed = span.children!.cast<TextSpan>().singleWhere(
        (s) => s.text == change,
      );
      expect(changed.style?.backgroundColor, isNotNull);
    }
  });

  testWidgets(
    'literal search navigates occurrences and split mode counts shared context once',
    (tester) async {
      await mountPatch(
        tester,
        '@@ -10,2 +20,2 @@\n-Needle old\n+needle new\n needle context\n',
      );
      await tester.enterText(find.byType(TextField), 'needle');
      await tester.pumpAndSettle();
      expect(find.text('1/3'), findsOneWidget);
      await tester.tap(find.byTooltip('Next match'));
      await tester.pumpAndSettle();
      expect(find.text('2/3'), findsOneWidget);
      await tester.tap(find.byTooltip('Previous match'));
      await tester.pumpAndSettle();
      expect(find.text('1/3'), findsOneWidget);
      await tester.tap(find.text('Side by side'));
      await tester.pumpAndSettle();
      expect(find.text('1/3'), findsOneWidget);
      expect(find.text('Before'), findsOneWidget);
      expect(find.text('After'), findsOneWidget);
      expect(patchLine(' needle context'), findsNWidgets(2));
      await tester.tap(find.text('Changes only'));
      await tester.pumpAndSettle();
      expect(find.text('1/2'), findsOneWidget);
      expect(patchLine(' needle context'), findsNothing);
      await tester.enterText(find.byType(TextField), 'not found');
      await tester.pumpAndSettle();
      expect(find.text('0/0'), findsOneWidget);
      expect(
        tester
            .widget<IconButton>(
              find.byWidgetPredicate(
                (widget) =>
                    widget is IconButton && widget.tooltip == 'Next match',
              ),
            )
            .onPressed,
        isNull,
      );
    },
  );

  testWidgets(
    'large patch builds only visible rows and can jump to a distant match',
    (tester) async {
      final patch =
          '@@ -1,2000 +1,2000 @@\n${List.generate(2000, (i) => ' context line $i').join('\n')}';
      await mountPatch(tester, patch);
      expect(patchLine(' context line 0'), findsOneWidget);
      expect(patchLine(' context line 1999'), findsNothing);
      await tester.enterText(find.byType(TextField), 'line 1999');
      await tester.pumpAndSettle();
      expect(find.text('1/1'), findsOneWidget);
      expect(patchLine(' context line 1999'), findsOneWidget);
    },
  );

  testWidgets('portrait split keeps both panes and scrolls them together', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(360, 720);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final padding = 'a' * 80;
    await mountPatch(tester, '@@ -1 +1 @@\n-$padding old\n+$padding new');
    await tester.tap(find.text('Side by side'));
    await tester.pumpAndSettle();
    expect(tester.getCenter(find.text('Before')).dx, lessThan(180));
    expect(tester.getCenter(find.text('After')).dx, greaterThan(180));
    expect(tester.getCenter(find.text('After')).dx, lessThan(360));
    expect(find.byType(Slider), findsOneWidget);
    await tester.enterText(find.byType(TextField), 'new');
    await tester.pumpAndSettle();
    expect(find.text('1/1'), findsOneWidget);
    final slider = tester.widget<Slider>(find.byType(Slider));
    expect(slider.value, greaterThan(0));
    expect(tester.takeException(), isNull);
  });

  testWidgets('long lines remain available in full', (tester) async {
    final content = 'x' * 3000;
    await mountPatch(tester, '@@ -0,0 +1 @@\n+$content needle');
    await tester.enterText(find.byType(TextField), 'needle');
    await tester.pumpAndSettle();
    expect(find.text('1/1'), findsOneWidget);
    await tester.tap(find.byTooltip('View selected match'));
    await tester.pumpAndSettle();
    final text = tester.widget<SelectableText>(find.byType(SelectableText));
    expect(text.textSpan?.toPlainText(), '+$content needle');
  });
}
