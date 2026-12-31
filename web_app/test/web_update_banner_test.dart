import 'package:alera_web/src/app/theme/alera_web_theme.dart';
import 'package:alera_web/src/features/version/application/page_work.dart';
import 'package:alera_web/src/features/version/application/web_update_ports.dart';
import 'package:alera_web/src/features/version/domain/web_build.dart';
import 'package:alera_web/src/features/version/presentation/page_activity.dart';
import 'package:alera_web/src/features/version/presentation/web_update_banner.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  late int reloads;
  late ProviderContainer container;
  late OpenDialogs dialogs;
  late TextEditingController composer;

  Future<void> open(WidgetTester tester, {Locale? locale}) async {
    reloads = 0;
    dialogs = OpenDialogs();
    composer = TextEditingController();
    addTearDown(composer.dispose);
    container = ProviderContainer(
      overrides: [
        pageBuildProvider.overrideWithValue(
          WebBuild(builtAt: DateTime.utc(2027, 1, 1)),
        ),
        servedBuildReaderProvider.overrideWithValue(
          () async => DateTime.utc(2027, 1, 2),
        ),
        pageReloadProvider.overrideWithValue(() => reloads++),
      ],
    );
    // The narrowest phone in use.
    tester.view
      ..physicalSize = const Size(320, 640)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: MaterialApp(
          theme: buildAleraWebTheme(),
          locale: locale,
          supportedLocales: const [Locale('en'), Locale('zh', 'TW')],
          localizationsDelegates: GlobalMaterialLocalizations.delegates,
          navigatorObservers: [dialogs],
          builder: (_, child) =>
              WebUpdateBanner(dialogs: dialogs, child: child!),
          home: Scaffold(
            body: Align(
              alignment: .bottomCenter,
              child: TextField(controller: composer),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  // Its timer has to be gone before the test ends.
  void testBanner(String name, Future<void> Function(WidgetTester) body) =>
      testWidgets(name, (tester) async {
        await body(tester);
        container.dispose();
      });

  testBanner('takes its own row above the page and updates on request', (
    tester,
  ) async {
    await open(tester);
    final notice = find.text('A new version is available.');
    expect(notice, findsOneWidget);
    expect(
      tester.getTopLeft(find.byType(Scaffold)).dy,
      greaterThanOrEqualTo(tester.getBottomLeft(notice).dy),
    );
    expect(tester.getBottomLeft(find.byType(TextField)).dy, 640);
    expect(tester.takeException(), isNull);

    final button = find.byType(FilledButton);
    expect(tester.getSize(button).height, greaterThanOrEqualTo(44));
    await tester.tap(button);
    expect(reloads, 1);
  });

  testBanner('asks before what only lives in the page is lost', (tester) async {
    await open(tester, locale: const Locale('zh', 'TW'));
    container.read(pageWorkProvider).watch(() => true);
    await tester.tap(find.text('立即更新'));
    await tester.pump();
    expect(reloads, 0);
    expect(find.text('更新會遺失上傳中的檔案、尚未送出的訊息和對話框裡的內容。'), findsOneWidget);
    expect(tester.takeException(), isNull);

    await tester.tap(find.text('取消'));
    await tester.pump();
    expect(find.text('有新版本。'), findsOneWidget);
    await tester.tap(find.text('立即更新'));
    await tester.pump();
    await tester.tap(find.text('仍要更新'));
    expect(reloads, 1);
  });

  testBanner('asks before text typed into a dialog is lost', (tester) async {
    await open(tester);
    showDialog<void>(
      context: tester.element(find.byType(Scaffold)),
      builder: (_) => const AlertDialog(content: TextField()),
    ).ignore();
    await tester.pumpAndSettle();
    final work = container.read(pageWorkProvider);
    expect(work.wouldLose, isFalse, reason: 'an empty dialog loses nothing');
    await tester.enterText(find.byType(TextField).last, 'new name');
    await tester.tap(find.text('Update Now'));
    await tester.pump();
    expect(reloads, 0);
    expect(find.text('Update Anyway'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testBanner('typed text and open dialogs keep the page from reloading', (
    tester,
  ) async {
    await open(tester);
    final work = container.read(pageWorkProvider);
    expect(work.busy, isFalse);

    await tester.enterText(find.byType(TextField), 'half a thought');
    expect(work.busy, isTrue);
    expect(work.wouldLose, isFalse);
    composer.clear();
    expect(work.busy, isFalse);

    showDialog<void>(
      context: tester.element(find.byType(Scaffold)),
      builder: (_) => const AlertDialog(),
    ).ignore();
    await tester.pumpAndSettle();
    expect(work.busy, isTrue);
    Navigator.of(tester.element(find.byType(AlertDialog))).pop();
    await tester.pumpAndSettle();
    expect(work.busy, isFalse);
  });
}
