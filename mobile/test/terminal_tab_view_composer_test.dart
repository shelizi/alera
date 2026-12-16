import 'package:alera_mobile/src/app/localization/mobile_locale.dart';
import 'package:flutter_localizations/flutter_localizations.dart';

import 'dart:async';

import 'package:alera_mobile/src/app/lifecycle/app_lifecycle_controller.dart';
import 'package:alera_mobile/src/features/ai_dictation/application/mobile_ai_dictation_controller.dart';
import 'package:alera_mobile/src/features/ai_dictation/application/mobile_ai_dictation_settings_controller.dart';
import 'package:alera_mobile/src/features/ai_dictation/application/mobile_ai_dictation_state.dart';
import 'package:alera_mobile/src/features/ai_dictation/domain/mobile_ai_dictation_settings.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_accessory_layout_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_compose_bar.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_tab_view.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:xterm2/xterm.dart';

import 'support/fake_ai_dictation_settings.dart';
import 'support/fake_terminal_client.dart';
import 'support/memory_accessory_layout_repository.dart';

void main() {
  testWidgets('locale change retains attached terminal and unsent draft', (
    tester,
  ) async {
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')];
    addTearDown(client.dispose);
    final locale = ValueNotifier<Locale>(const Locale('en'));
    addTearDown(locale.dispose);
    const terminal = TerminalTabView(
      hostId: 'host-1',
      workspaceId: 'workspace-1',
      tabId: 'tab-1',
    );
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          terminalClientProvider('host-1').overrideWith((ref) async => client),
          workspaceClientProvider('host-1').overrideWith((ref) async => client),
          appLifecycleControllerProvider.overrideWith(
            _ComposerLifecycleController.new,
          ),
          accessoryLayoutRepositoryProvider.overrideWithValue(
            MemoryAccessoryLayoutRepository(),
          ),
        ],
        child: ValueListenableBuilder<Locale>(
          valueListenable: locale,
          builder: (_, value, _) => MaterialApp(
            locale: value,
            supportedLocales: mobileSupportedLocales,
            localizationsDelegates: GlobalMaterialLocalizations.delegates,
            home: const Scaffold(body: terminal),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final attachments = client.attachments.length;
    expect(attachments, 1);
    await tester.enterText(find.byType(TextField), 'echo {key}');
    await tester.pump();
    final controller = tester
        .widget<TextField>(find.byType(TextField))
        .controller!;
    controller.selection = const TextSelection.collapsed(offset: 5);
    await tester.pump();
    for (final (language, send) in [
      (const Locale('zh', 'TW'), '傳送'),
      (const Locale('zh', 'CN'), '发送'),
      (const Locale('ja', 'JP'), '送信'),
    ]) {
      locale.value = language;
      await tester.pumpAndSettle();
      expect(find.byTooltip(send), findsOneWidget);
      expect(
        tester.widget<TextField>(find.byType(TextField)).controller,
        same(controller),
      );
      expect(controller.text, 'echo {key}');
      expect(controller.selection.extentOffset, 5);
      expect(client.attachments.length, attachments);
      expect(client.writes, isEmpty);
      expect(find.byType(TerminalView), findsOneWidget);
      expect(tester.takeException(), isNull);
    }
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('Dictation remains available when the terminal draft has text', (
    tester,
  ) async {
    final sent = <String>[];
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          mobileAiDictationControllerProvider(
            'host-1',
            'terminal-tab-1',
          ).overrideWith(_FakeDictationController.new),
          mobileAiDictationSettingsControllerProvider.overrideWith(
            () => FakeMobileAiDictationSettingsController(
              const MobileAiDictationSettings(enabled: true),
            ),
          ),
        ],
        child: MaterialApp(
          home: Scaffold(
            body: TerminalComposeBar(
              hostId: 'host-1',
              tabId: 'tab-1',
              onSend: (text, {required withEnter}) => sent.add(text),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byTooltip('Start Dictation'), findsOneWidget);
    await tester.enterText(find.byType(TextField), 'echo hola');
    await tester.pump();
    expect(find.byTooltip('Start Dictation'), findsOneWidget);
    expect(find.byTooltip('Send'), findsOneWidget);
    await tester.tap(find.byTooltip('Start Dictation'));
    await tester.pump();
    expect(
      tester.widget<TextField>(find.byType(TextField)).controller?.text,
      'echo hola mundo',
    );
    expect(sent, isEmpty);
  });

  testWidgets('The composer outlives a session reload with its text', (
    tester,
  ) async {
    // A reload used to replace the whole column, disposing the controller that
    // an in-flight attachment pick was waiting to write its path into.
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')];
    addTearDown(client.dispose);
    final lifecycle = _ComposerLifecycleController();

    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          terminalClientProvider('host-1').overrideWith((ref) async => client),
          workspaceClientProvider('host-1').overrideWith((ref) async => client),
          appLifecycleControllerProvider.overrideWith(() => lifecycle),
          accessoryLayoutRepositoryProvider.overrideWithValue(
            MemoryAccessoryLayoutRepository(),
          ),
        ],
        child: const MaterialApp(
          home: Scaffold(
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

    await tester.enterText(find.byType(TextField), 'echo hola');
    await tester.pump();
    expect(find.byType(TerminalView), findsOneWidget);

    final reattach = Completer<void>();
    client
      ..attachCompletion = reattach.future
      ..probeError = StateError('connection gone');
    lifecycle.setLifecycleState(.inactive);
    lifecycle.setLifecycleState(.resumed);
    for (var frame = 0; frame < 10 && client.attachments.length < 2; frame++) {
      await tester.pump(const Duration(milliseconds: 20));
    }

    expect(client.attachments, hasLength(2));
    expect(find.byType(TerminalView), findsNothing);
    expect(find.byType(TerminalComposeBar), findsOneWidget);
    expect(
      tester.widget<TextField>(find.byType(TextField)).controller?.text,
      'echo hola',
    );

    reattach.complete();
    await tester.pumpAndSettle();
    expect(
      tester.widget<TextField>(find.byType(TextField)).controller?.text,
      'echo hola',
    );
  });
}

class _FakeDictationController extends MobileAiDictationController {
  @override
  MobileAiDictationState build(String hostId, String targetKey) =>
      const MobileAiDictationState();

  @override
  Future<void> start({
    required void Function(String text) onText,
    String? workspaceId,
    String? tabId,
  }) async {
    onText(' mundo');
  }
}

class _ComposerLifecycleController extends AppLifecycleController {
  @override
  AppLifecycleState build() => AppLifecycleState.resumed;

  void setLifecycleState(AppLifecycleState next) {
    state = next;
  }
}
