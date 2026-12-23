import 'package:alera_mobile/src/app/localization/mobile_locale.dart';
import 'package:flutter_localizations/flutter_localizations.dart';

import 'dart:convert';

import 'package:alera_mobile/src/app/theme/alera_theme.dart';
import 'package:alera_mobile/src/features/terminal/application/mobile_terminal_display_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_accessory_layout_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/domain/mobile_terminal_display_prefs.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_tab_view.dart';
import 'package:alera_mobile/src/features/terminal/presentation/mobile_terminal_display_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'package:xterm2/xterm.dart';

import 'support/fake_terminal_client.dart';
import 'support/memory_accessory_layout_repository.dart';

class _FailingRepository implements MobileTerminalDisplayRepository {
  int attempts = 0;
  @override
  Future<MobileTerminalDisplayPrefs> load() async =>
      MobileTerminalDisplayPrefs.defaults;
  @override
  Future<void> save(MobileTerminalDisplayPrefs prefs) async {
    attempts++;
    if (attempts == 1) throw StateError('storage unavailable');
  }
}

Finder get _field => find.widgetWithText(TextField, 'Type a command');
TerminalView _view(WidgetTester tester) =>
    tester.widget<TerminalView>(find.byType(TerminalView));

Future<void> _tap(WidgetTester tester, Finder finder) async {
  await tester.ensureVisible(finder);
  await tester.pumpAndSettle();
  expect(finder.hitTestable(), findsOneWidget);
  await tester.tap(finder);
  await tester.pumpAndSettle();
}

Future<void> _mount(
  WidgetTester tester,
  FakeTerminalClient client, {
  MobileTerminalDisplayRepository? repository,
}) async {
  tester.view.physicalSize = const Size(320, 740);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  addTearDown(tester.view.resetViewInsets);
  addTearDown(client.dispose);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        terminalClientProvider('host-1').overrideWith((_) async => client),
        workspaceClientProvider('host-1').overrideWith((_) async => client),
        accessoryLayoutRepositoryProvider.overrideWithValue(
          MemoryAccessoryLayoutRepository(),
        ),
        if (repository != null)
          mobileTerminalDisplayRepositoryProvider.overrideWithValue(repository),
      ],
      child: MaterialApp(
        theme: buildAleraMobileDarkTheme(),
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(1.25)),
          child: child!,
        ),
        home: const Scaffold(
          body: TerminalTabView(
            hostId: 'host-1',
            workspaceId: 'workspace-1',
            tabId: 'tab-1',
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('locale switch keeps terminal display draft without saving', (
    tester,
  ) async {
    final repository = _FailingRepository();
    final locale = ValueNotifier<Locale>(const Locale('en'));
    addTearDown(locale.dispose);
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          mobileTerminalDisplayRepositoryProvider.overrideWithValue(repository),
        ],
        child: ValueListenableBuilder<Locale>(
          valueListenable: locale,
          builder: (_, language, _) => MaterialApp(
            locale: language,
            supportedLocales: mobileSupportedLocales,
            localizationsDelegates: GlobalMaterialLocalizations.delegates,
            home: const MobileTerminalDisplayScreen(),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Increase font size'));
    await tester.pumpAndSettle();
    expect(find.text('Font size · 14'), findsOneWidget);
    locale.value = const Locale('zh', 'TW');
    await tester.pumpAndSettle();
    expect(find.text('終端機顯示'), findsOneWidget);
    expect(find.text('字型大小 · 14'), findsOneWidget);
    expect(find.text('套用顯示設定'), findsOneWidget);
    expect(repository.attempts, 0);
    locale.value = const Locale('ja', 'JP');
    await tester.pumpAndSettle();
    expect(find.text('フォントサイズ · 14'), findsOneWidget);
    expect(repository.attempts, 0);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox());
  });

  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() {
    FlutterSecureStorage.setMockInitialValues({});
    SharedPreferences.setMockInitialValues({});
  });

  test(
    'invalid local preferences fall back or clamp and saved preferences reload',
    () async {
      SharedPreferences.setMockInitialValues({
        mobileTerminalDisplayPrefsKey: '{"fontSize":100,"lineHeight":0.2,"compactPadding":true,"cursorBlink":"bad"}',
      });
      final repository = LocalMobileTerminalDisplayRepository();
      final loaded = await repository.load();
      expect(loaded.fontSize, 22);
      expect(loaded.lineHeight, 1);
      expect(loaded.compactPadding, isTrue);
      expect(loaded.cursorBlink, isFalse);
      final updated = loaded.copyWith(
        fontSize: 15,
        lineHeight: 1.4,
        cursorBlink: true,
      );
      await repository.save(updated);
      expect(await LocalMobileTerminalDisplayRepository().load(), updated);
      SharedPreferences.setMockInitialValues({
        mobileTerminalDisplayPrefsKey: '{invalid',
      });
      expect(await repository.load(), MobileTerminalDisplayPrefs.defaults);
    },
  );

  testWidgets(
    'reading mode expands live output, preserves composer, and remains usable in landscape',
    (tester) async {
      final client = FakeTerminalClient()
        ..tabs = [fakeTab(id: 'tab-1', title: 'Terminal')];
      await _mount(tester, client);
      client.emitOutput(
        'session-tab-1',
        .fromList(utf8.encode('live history')),
      );
      await tester.pumpAndSettle();
      final terminal = _view(tester).terminal;
      final attachments = client.attachments.length;
      await tester.enterText(_field, 'not sent');
      final height = tester.getSize(find.byType(TerminalView)).height;
      await _tap(tester, find.byTooltip('Enter reading mode'));
      expect(_view(tester).terminal, same(terminal));
      expect(_view(tester).readOnly, isTrue);
      expect(_view(tester).controller!.suspendedPointerInputs, isFalse);
      expect(_view(tester).controller!.pointerInput.inputs, {
        PointerInput.scroll,
      });
      expect(find.byTooltip('Send'), findsNothing);
      expect(find.byTooltip('More terminal keys'), findsNothing);
      expect(
        tester.getSize(find.byType(TerminalView)).height,
        greaterThan(height),
      );
      expect(find.byTooltip('Search Terminal').hitTestable(), findsOneWidget);
      expect(client.attachments, hasLength(attachments));
      expect(client.writes, isEmpty);
      tester.view.physicalSize = const Size(740, 320);
      await tester.pumpAndSettle();
      expect(find.text('Exit').hitTestable(), findsOneWidget);
      expect(
        find.byTooltip('Terminal display settings').hitTestable(),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
      tester.view.physicalSize = const Size(320, 740);
      await tester.pumpAndSettle();
      await _tap(tester, find.text('Exit'));
      expect(_view(tester).terminal, same(terminal));
      expect(_view(tester).controller!.suspendedPointerInputs, isFalse);
      expect(_view(tester).controller!.pointerInput.inputs, {
        PointerInput.tap,
        PointerInput.scroll,
      });
      expect(tester.widget<TextField>(_field).controller!.text, 'not sent');
      expect(terminal.buffer.getText(), contains('live history'));
      expect(client.writes, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'reading mode suppresses direct keyboard and TUI mouse input, then restores direct mode',
    (tester) async {
      final client = FakeTerminalClient()
        ..tabs = [fakeTab(id: 'tab-1', title: 'Terminal')];
      await _mount(tester, client);
      await _tap(tester, find.byTooltip('Switch To Direct Input'));
      expect(_view(tester).readOnly, isFalse);
      client.emitOutput(
        'session-tab-1',
        .fromList(utf8.encode('\x1b[?1049h\x1b[?1003;1006hTUI')),
      );
      await tester.pumpAndSettle();
      final terminal = _view(tester).terminal;
      expect(terminal.isUsingAltBuffer, isTrue);
      await _tap(tester, find.byTooltip('Enter reading mode'));
      expect(_view(tester).hardwareKeyboardOnly, isTrue);
      expect(_view(tester).readOnly, isTrue);
      expect(_view(tester).controller!.pointerInput.inputs, {
        PointerInput.scroll,
      });
      client.writes.clear();
      await tester.tapAt(tester.getCenter(find.byType(TerminalView)));
      await tester.sendKeyEvent(LogicalKeyboardKey.keyA);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(client.writes, isEmpty);
      // Scrolling an alternate-screen TUI still routes wheel reports in reading mode.
      await tester.drag(
        find.byType(TerminalView),
        const Offset(0, 220),
        kind: PointerDeviceKind.touch,
      );
      await tester.pumpAndSettle();
      final scrollPayload = client.writes.map(utf8.decode).join();
      expect(scrollPayload, contains('\x1b[<64;'));
      await _tap(tester, find.text('Exit'));
      expect(_view(tester).terminal, same(terminal));
      expect(_view(tester).readOnly, isFalse);
      expect(_view(tester).controller!.suspendedPointerInputs, isFalse);
      expect(_view(tester).controller!.pointerInput.inputs, {
        PointerInput.tap,
        PointerInput.scroll,
      });
      expect(find.byTooltip('Switch To Compose Input'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'display edits are preview-only until apply and survive reopening the settings',
    (tester) async {
      final client = FakeTerminalClient()
        ..tabs = [fakeTab(id: 'tab-1', title: 'Terminal')];
      await _mount(tester, client);
      final terminal = _view(tester).terminal;
      await _tap(tester, find.byTooltip('Enter reading mode'));
      final initialWidth = terminal.viewWidth;
      await _tap(tester, find.byTooltip('Terminal display settings'));
      await _tap(tester, find.byTooltip('Increase font size'));
      expect(find.text('Font size · 14'), findsOneWidget);
      expect(terminal.viewWidth, initialWidth);
      expect(
        await LocalMobileTerminalDisplayRepository().load(),
        MobileTerminalDisplayPrefs.defaults,
      );
      await tester.pageBack();
      await tester.pumpAndSettle();
      expect(_view(tester).textStyle.fontSize, 13);
      await _tap(tester, find.byTooltip('Terminal display settings'));
      await _tap(tester, find.byTooltip('Increase font size'));
      await _tap(tester, find.text('Compact margins'));
      expect(find.text('Apply display settings').hitTestable(), findsOneWidget);
      await _tap(tester, find.text('Apply display settings'));
      expect(_view(tester).terminal, same(terminal));
      expect(_view(tester).textStyle.fontSize, 14);
      expect(_view(tester).padding, const EdgeInsets.all(4));
      final prefs = await LocalMobileTerminalDisplayRepository().load();
      expect(prefs.fontSize, 14);
      expect(prefs.compactPadding, isTrue);
      await _tap(tester, find.byTooltip('Terminal display settings'));
      expect(find.text('Font size · 14'), findsOneWidget);
      await _tap(tester, find.byTooltip('Reset terminal display'));
      await _tap(tester, find.text('Apply display settings'));
      expect(_view(tester).textStyle.fontSize, 13);
      expect(
        await LocalMobileTerminalDisplayRepository().load(),
        MobileTerminalDisplayPrefs.defaults,
      );
      expect(client.attachments, hasLength(1));
      expect(client.writes, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'failed settings save does not apply preview and can be retried',
    (tester) async {
      final client = FakeTerminalClient()
        ..tabs = [fakeTab(id: 'tab-1', title: 'Terminal')];
      final repository = _FailingRepository();
      await _mount(tester, client, repository: repository);
      final terminal = _view(tester).terminal;
      await _tap(tester, find.byTooltip('Enter reading mode'));
      await _tap(tester, find.byTooltip('Terminal display settings'));
      await _tap(tester, find.byTooltip('Decrease font size'));
      await _tap(tester, find.text('Apply display settings'));
      expect(find.byType(MobileTerminalDisplayScreen), findsOneWidget);
      expect(
        find.text('Could not save display settings. Try again.'),
        findsOneWidget,
      );
      expect(find.text('Font size · 12'), findsOneWidget);
      await tester.pump(const Duration(seconds: 5));
      await tester.pumpAndSettle();
      await _tap(tester, find.text('Apply display settings'));
      expect(repository.attempts, 2);
      expect(_view(tester).terminal, same(terminal));
      expect(_view(tester).textStyle.fontSize, 12);
      expect(tester.takeException(), isNull);
    },
  );
}
