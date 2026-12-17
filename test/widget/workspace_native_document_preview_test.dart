import 'package:alera/src/features/workbench/presentation/workspace_native_document_preview.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  const channel = MethodChannel('test/native_document_preview');
  final messenger =
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  late List<MethodCall> calls;
  late int openResult;
  late int updateResult;
  late bool pluginThrows;
  late int openExternal;

  setUp(() {
    calls = [];
    openResult = 41;
    updateResult = 1;
    pluginThrows = false;
    openExternal = 0;
    messenger.setMockMethodCallHandler(channel, (call) async {
      calls.add(call);
      if (pluginThrows) throw MissingPluginException();
      return switch (call.method) {
        'open' => openResult,
        'update' => updateResult,
        'close' => null,
        _ => throw StateError(call.method),
      };
    });
  });

  tearDown(() => messenger.setMockMethodCallHandler(channel, null));

  Widget surface({bool enabled = true, String path = 'report.xlsx'}) =>
      MaterialApp(
        home: Scaffold(
          body: WorkspaceNativeDocumentPreview(
            root: r'C:\workspace',
            relativePath: path,
            channel: channel,
            platformEnabled: enabled,
            fallback: TextButton(
              onPressed: () => openExternal++,
              child: const Text('Original platform fallback'),
            ),
            onOpenWithDefaultApplication: () => openExternal++,
          ),
        ),
      );

  Future<void> tick(WidgetTester tester) async {
    await tester.pump(const Duration(milliseconds: 110));
    await tester.pump();
  }

  Future<void> disposeSurface(WidgetTester tester) async {
    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pump();
  }

  testWidgets('non-Windows preserves fallback without invoking native code', (
    tester,
  ) async {
    await tester.pumpWidget(surface(enabled: false));
    await tick(tester);
    expect(calls, isEmpty);
    await tester.tap(find.text('Original platform fallback'));
    expect(openExternal, 1);
    await disposeSurface(tester);
  });

  testWidgets('missing handler or missing worker preserves original fallback', (
    tester,
  ) async {
    openResult = 0;
    await tester.pumpWidget(surface());
    await tick(tester);
    expect(find.text('Original platform fallback'), findsOneWidget);
    expect(calls.where((call) => call.method == 'open'), hasLength(1));
    await tester.tap(find.text('Original platform fallback'));
    expect(openExternal, 1);
    await disposeSurface(tester);
  });

  testWidgets(
    'native preview retains explicit open action and closes on removal',
    (tester) async {
      await tester.pumpWidget(surface());
      await tick(tester);
      expect(find.text('Original platform fallback'), findsNothing);
      expect(find.byType(CircularProgressIndicator), findsNothing);
      expect(calls.where((call) => call.method == 'open'), hasLength(1));
      final open = calls.firstWhere((call) => call.method == 'open');
      expect(open.arguments['path'], 'report.xlsx');
      expect(open.arguments['right'], greaterThan(open.arguments['left']));
      await tester.tap(find.text('Open with Default Application'));
      expect(openExternal, 1);
      await disposeSurface(tester);
      expect(calls.where((call) => call.method == 'close'), hasLength(1));
    },
  );

  testWidgets('worker failure while loading closes it and stops retries', (
    tester,
  ) async {
    updateResult = 0;
    await tester.pumpWidget(surface());
    await tick(tester);
    expect(find.byType(CircularProgressIndicator), findsOneWidget);
    updateResult = -1;
    await tick(tester);
    expect(find.text('Original platform fallback'), findsOneWidget);
    expect(calls.where((call) => call.method == 'close'), hasLength(1));
    final count = calls.length;
    await tick(tester);
    expect(calls, hasLength(count));
    await disposeSurface(tester);
  });

  testWidgets('resize and pause do not restore startup controls after ready', (
    tester,
  ) async {
    await tester.pumpWidget(surface(path: 'report.docx'));
    await tick(tester);
    Map bounds() =>
        calls.lastWhere((call) => call.method == 'update').arguments as Map;
    final initial = Map.of(bounds());
    expect(find.text('Cancel'), findsNothing);
    for (final status in [0, 2, 0, 1]) {
      updateResult = status;
      await tick(tester);
      expect(find.byType(CircularProgressIndicator), findsNothing);
      expect(find.text('Cancel'), findsNothing);
      expect(bounds()['top'], initial['top']);
      expect(bounds()['bottom'], initial['bottom']);
      expect(calls.where((call) => call.method == 'open'), hasLength(1));
    }
    await disposeSurface(tester);
  });

  test('Office containers are routed directly to native preview', () {
    for (final path in [
      'large.docx',
      'Report.DOCX',
      'book.xlsx',
      'slides.pptx',
    ]) {
      expect(workspaceNativeOfficeDocumentPath(path), isTrue);
    }
    for (final path in [
      'docx',
      'readme.txt',
      'report.docx.txt',
      'report.pdf',
    ]) {
      expect(workspaceNativeOfficeDocumentPath(path), isFalse);
    }
  });

  testWidgets('large document timeout shows actual reason and allows retry', (
    tester,
  ) async {
    updateResult = 0;
    await tester.pumpWidget(surface(path: 'large.docx'));
    await tick(tester);
    expect(find.text('Cancel'), findsOneWidget);
    updateResult = -8;
    await tick(tester);
    expect(
      find.textContaining('The document preview timed out.'),
      findsOneWidget,
    );
    expect(find.text('Original platform fallback'), findsOneWidget);
    expect(openExternal, 0);
    updateResult = 1;
    openResult = 42;
    await tester.tap(find.text('Retry preview'));
    await tick(tester);
    expect(find.text('Original platform fallback'), findsNothing);
    expect(calls.where((call) => call.method == 'open'), hasLength(2));
    await disposeSurface(tester);
  });

  testWidgets('cancel while loading retires worker without external launch', (
    tester,
  ) async {
    updateResult = 0;
    await tester.pumpWidget(surface(path: 'large.docx'));
    await tick(tester);
    await tester.tap(find.text('Cancel'));
    await tick(tester);
    expect(find.text('Document preview canceled.'), findsOneWidget);
    expect(find.text('Original platform fallback'), findsOneWidget);
    expect(calls.where((call) => call.method == 'close'), hasLength(1));
    expect(openExternal, 0);
    final count = calls.length;
    await tick(tester);
    expect(calls, hasLength(count));
    await disposeSurface(tester);
  });

  test('reading widths distinguish Word and spreadsheet viewports', () {
    expect(workspaceNativeDocumentCenteredWidth('report.DOCX'), 960);
    expect(workspaceNativeDocumentCenteredWidth('workbook.xlsx'), 1280);
    expect(workspaceNativeDocumentCenteredWidth('unknown.bin'), isNull);
  });

  testWidgets(
    'wide Word preview centers and fits without restarting native worker',
    (tester) async {
      tester.view.devicePixelRatio = 1.5;
      tester.view.physicalSize = const Size(2400, 1350);
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      await tester.pumpWidget(surface(path: 'report.docx'));
      await tick(tester);
      Map bounds() =>
          calls.lastWhere((call) => call.method == 'update').arguments as Map;
      final dpr = tester.view.devicePixelRatio;
      expect(bounds()['left'], closeTo(320 * dpr, 1));
      expect(bounds()['right'], closeTo(1280 * dpr, 1));
      final openCount = calls.where((call) => call.method == 'open').length;
      await tester.tap(find.byTooltip('Fit preview to width'));
      await tick(tester);
      expect(bounds()['left'], 0);
      expect(bounds()['right'], closeTo(1600 * dpr, 1));
      expect(
        calls.where((call) => call.method == 'open'),
        hasLength(openCount),
      );
      await tester.tap(find.byTooltip('Center preview'));
      await tick(tester);
      expect(bounds()['left'], closeTo(320 * dpr, 1));
      expect(bounds()['right'], closeTo(1280 * dpr, 1));
      tester.view.physicalSize = const Size(1050, 900);
      await tick(tester);
      expect(bounds()['left'], 0);
      expect(bounds()['right'], closeTo(700 * dpr, 1));
      expect(
        calls.where((call) => call.method == 'open'),
        hasLength(openCount),
      );
      await disposeSurface(tester);
    },
  );

  testWidgets(
    'an active modal hides the native HWND and dismissal resumes it',
    (tester) async {
      await tester.pumpWidget(surface());
      await tick(tester);
      final context = tester.element(
        find.byType(WorkspaceNativeDocumentPreview),
      );
      final dialog = showDialog<void>(
        context: context,
        builder: (_) => const AlertDialog(content: Text('Modal')),
      );
      await tester.pump(const Duration(milliseconds: 250));
      await tick(tester);
      expect(
        calls.lastWhere((call) => call.method == 'update').arguments['visible'],
        false,
      );
      Navigator.of(context, rootNavigator: true).pop();
      await tester.pump(const Duration(milliseconds: 250));
      await tick(tester);
      await dialog;
      expect(
        calls.lastWhere((call) => call.method == 'update').arguments['visible'],
        true,
      );
      expect(calls.where((call) => call.method == 'open'), hasLength(1));
      await disposeSurface(tester);
    },
  );

  testWidgets('missing plugin is a graceful fallback', (tester) async {
    pluginThrows = true;
    await tester.pumpWidget(surface());
    await tick(tester);
    expect(find.text('Original platform fallback'), findsOneWidget);
    await disposeSurface(tester);
  });

  testWidgets(
    'changing the document closes the old worker before reusing view',
    (tester) async {
      await tester.pumpWidget(surface());
      await tick(tester);
      openResult = 42;
      await tester.pumpWidget(surface(path: 'document.docx'));
      await tick(tester);
      expect(
        calls
            .where((call) => call.method == 'close')
            .map((call) => call.arguments['id']),
        contains(41),
      );
      expect(
        calls.lastWhere((call) => call.method == 'open').arguments['path'],
        'document.docx',
      );
      await disposeSurface(tester);
      expect(
        calls.lastWhere((call) => call.method == 'close').arguments['id'],
        42,
      );
    },
  );
}
