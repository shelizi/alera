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
