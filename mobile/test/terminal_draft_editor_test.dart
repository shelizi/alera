import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/app/theme/alera_theme.dart';
import 'package:alera_mobile/src/features/ai_dictation/application/mobile_ai_dictation_controller.dart';
import 'package:alera_mobile/src/features/ai_dictation/application/mobile_ai_dictation_settings_controller.dart';
import 'package:alera_mobile/src/features/ai_dictation/application/mobile_ai_dictation_state.dart';
import 'package:alera_mobile/src/features/ai_dictation/domain/mobile_ai_dictation_settings.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_accessory_layout_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/domain/terminal_compose_draft.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_draft_editor_screen.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_ai_dictation_settings.dart';
import 'support/fake_terminal_client.dart';
import 'support/memory_accessory_layout_repository.dart';

Finder get _inline => find.byWidgetPredicate(
  (w) => w is TextField && w.decoration?.hintText == 'Type a command',
);
Finder get _expanded => find.byKey(const ValueKey('expanded-terminal-draft'));
String _text(WidgetTester tester, Finder field) =>
    tester.widget<TextField>(field).controller!.text;

void _phone(WidgetTester tester) {
  tester.view.physicalSize = const Size(320, 740);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  addTearDown(tester.view.resetViewInsets);
}

Widget _scaled(BuildContext context, Widget? child) => MediaQuery(
  data: MediaQuery.of(context).copyWith(textScaler: TextScaler.linear(1.25)),
  child: child!,
);

Future<void> _tap(WidgetTester tester, Finder finder) async {
  await tester.ensureVisible(finder);
  await tester.pumpAndSettle();
  expect(finder.hitTestable(), findsOneWidget);
  await tester.tap(finder);
  await tester.pumpAndSettle();
}

Future<void> _mount(WidgetTester tester, FakeTerminalClient client) async {
  _phone(tester);
  addTearDown(client.dispose);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        terminalClientProvider('host-1').overrideWith((_) async => client),
        workspaceClientProvider('host-1').overrideWith((_) async => client),
        accessoryLayoutRepositoryProvider.overrideWithValue(
          MemoryAccessoryLayoutRepository(),
        ),
      ],
      child: MaterialApp(
        theme: buildAleraMobileDarkTheme(),
        builder: _scaled,
        home: const WorkspaceTabsScreen(
          hostId: 'host-1',
          initialTabId: 'tab-1',
          workspace: WorkspaceSummary(
            id: 'workspace-1',
            projectId: 'project-1',
            name: 'Workspace',
            path: '/repo',
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

class _Voice extends MobileAiDictationController {
  void Function(String)? callback;
  @override
  MobileAiDictationState build(String hostId, String targetKey) =>
      MobileAiDictationState(
        stage: MobileAiDictationStage.idle,
        duration: const Duration(seconds: 4),
        segmentCount: 3,
      );
  @override
  Future<void> start({
    required void Function(String text) onText,
    String? workspaceId,
    String? tabId,
  }) async {
    callback = onText;
    state = const MobileAiDictationState(
      stage: MobileAiDictationStage.recorded,
      duration: Duration(seconds: 4),
      segmentCount: 3,
    );
  }

  void completeTranscript() {
    callback?.call('voice text');
    state = const MobileAiDictationState();
  }

  @override
  Future<void> removeRecording() async {
    state = const MobileAiDictationState();
  }

  @override
  Future<void> playPause() async {
    state = state.copyWith(
      stage: state.stage == MobileAiDictationStage.playing
          ? MobileAiDictationStage.recorded
          : MobileAiDictationStage.playing,
    );
  }

  @override
  Future<void> seek(Duration position) async {
    state = state.copyWith(playbackPosition: position);
  }
}

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  test('only confirmed nonempty Enter submissions are retained, bounded and deduplicated', () async {
    final model = TerminalComposeDraft();
    Future<void> send(
      String value, {
      bool enter = true,
      bool fail = false,
    }) async {
      model.update(TextEditingValue(text: value));
      await model.send((text, {required withEnter}) async {
        if (fail) throw TimeoutException('not confirmed');
      }, withEnter: enter);
    }

    await send('first');
    await send('second');
    await send('first');
    await send('password text without Enter', enter: false);
    await send('   ');
    await send('unconfirmed', fail: true);
    expect(model.history, ['first', 'second']);
    await send('x' * (TerminalComposeDraft.maxHistoryEntryChars + 1));
    expect(model.history, ['first', 'second']);
    for (var i = 0; i < 40; i++) {
      await send('command $i');
    }
    expect(model.history, hasLength(TerminalComposeDraft.maxHistoryEntries));
    expect(model.history.first, 'command 39');
    for (var i = 0; i < 8; i++) {
      await send('$i${'x' * (TerminalComposeDraft.maxHistoryEntryChars - 1)}');
    }
    expect(
      model.history.fold<int>(0, (sum, item) => sum + item.length),
      lessThanOrEqualTo(TerminalComposeDraft.maxHistoryChars),
    );
    expect(model.history, hasLength(4));
    final remove = model.history.first;
    model.removeHistory(remove);
    expect(model.history, isNot(contains(remove)));
    model.clearHistory();
    expect(model.history, isEmpty);
  });

  testWidgets(
    'expanded editor is keyboard safe and shares the multiline draft without sending',
    (tester) async {
      final client = FakeTerminalClient()
        ..tabs = [
          fakeTab(id: 'tab-1', title: 'First'),
          fakeTab(id: 'tab-2', title: 'Second'),
        ];
      await _mount(tester, client);
      await tester.enterText(_inline, 'initial draft');
      tester.view.viewInsets = const FakeViewPadding(bottom: 240);
      await tester.pumpAndSettle();
      expect(find.byTooltip('Expand composer').hitTestable(), findsOneWidget);
      await _tap(tester, find.byTooltip('Expand composer'));
      expect(_text(tester, _expanded), 'initial draft');
      final long = List.generate(20, (i) => 'line $i 中文').join('\n');
      await tester.enterText(_expanded, long);
      await tester.pumpAndSettle();
      expect(find.text('Done').hitTestable(), findsOneWidget);
      expect(tester.getBottomRight(find.text('Done')).dy, lessThan(500));
      expect(tester.getSize(_expanded).height, greaterThan(100));
      expect(client.writes, isEmpty);
      await _tap(tester, find.text('Done'));
      tester.view.resetViewInsets();
      await tester.pumpAndSettle();
      expect(_text(tester, _inline), long);
      await _tap(tester, find.text('Second'));
      expect(_text(tester, _inline), isEmpty);
      await _tap(tester, find.text('First'));
      expect(_text(tester, _inline), long);
      expect(client.writes, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'sent history filters, restores with confirmation, and stays private to the tab',
    (tester) async {
      final client = FakeTerminalClient()
        ..tabs = [
          fakeTab(id: 'tab-1', title: 'First'),
          fakeTab(id: 'tab-2', title: 'Second'),
        ];
      await _mount(tester, client);
      for (final text in ['git status', 'echo second']) {
        await tester.enterText(_inline, text);
        await _tap(tester, find.byTooltip('Send'));
      }
      expect(client.writes, [
        utf8.encode('git status'),
        utf8.encode('echo second'),
      ]);
      await tester.enterText(_inline, 'unsent ');
      await _tap(tester, find.byTooltip('Expand composer'));
      await _tap(tester, find.byTooltip('Sent history'));
      expect(find.text('git status'), findsOneWidget);
      expect(find.text('echo second'), findsOneWidget);
      final filter = find.widgetWithText(TextField, 'Filter sent inputs');
      await tester.enterText(filter, 'status');
      await tester.pumpAndSettle();
      expect(find.text('echo second'), findsNothing);
      await _tap(tester, find.text('git status'));
      await _tap(tester, find.text('Cancel'));
      expect(_text(tester, _expanded), 'unsent ');
      await _tap(tester, find.byTooltip('Sent history'));
      await _tap(tester, find.text('git status'));
      await _tap(tester, find.text('Insert'));
      expect(_text(tester, _expanded), 'unsent git status');
      await _tap(tester, find.byTooltip('Sent history'));
      await _tap(tester, find.text('echo second'));
      await _tap(tester, find.text('Replace'));
      expect(_text(tester, _expanded), 'echo second');
      await _tap(tester, find.byTooltip('Sent history'));
      await _tap(tester, find.byTooltip('Clear sent history'));
      await _tap(tester, find.text('Cancel'));
      expect(find.text('git status'), findsOneWidget);
      await _tap(tester, find.byTooltip('Clear sent history'));
      await _tap(tester, find.widgetWithText(FilledButton, 'Clear'));
      expect(find.text('No confirmed sent inputs'), findsOneWidget);
      await tester.pageBack();
      await tester.pumpAndSettle();
      expect(_text(tester, _expanded), 'echo second');
      await _tap(tester, find.text('Done'));
      expect(_text(tester, _inline), 'echo second');
      expect(client.writes, hasLength(2));
      await _tap(tester, find.byTooltip('Send'));
      await _tap(tester, find.text('Second'));
      await _tap(tester, find.byTooltip('Expand composer'));
      await _tap(tester, find.byTooltip('Sent history'));
      expect(find.text('No confirmed sent inputs'), findsOneWidget);
      expect(client.writes, hasLength(3));
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'expanded editor attaches and reviews dictation on a narrow phone',
    (tester) async {
      _phone(tester);
      final draft = TerminalComposeDraft(
        const TextEditingValue(
          text: 'prompt',
          selection: TextSelection.collapsed(offset: 6),
        ),
      );
      final voice = _Voice();
      var picks = 0;
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            mobileAiDictationControllerProvider(
              'host-1',
              'terminal-tab-1-expanded',
            ).overrideWith(() => voice),
            mobileAiDictationSettingsControllerProvider.overrideWith(
              () => FakeMobileAiDictationSettingsController(
                const MobileAiDictationSettings(enabled: true),
              ),
            ),
          ],
          child: MaterialApp(
            theme: buildAleraMobileDarkTheme(),
            builder: _scaled,
            home: TerminalDraftEditorScreen(
              hostId: 'host-1',
              tabId: 'tab-1',
              draft: draft,
              onPickAttachments: () async {
                picks++;
                return ['src/main.rs'];
              },
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      tester.view.viewInsets = const FakeViewPadding(bottom: 240);
      await tester.pumpAndSettle();
      await _tap(tester, find.byTooltip('Add Attachment'));
      expect(picks, 1);
      expect(_text(tester, _expanded), 'prompt\nsrc/main.rs');
      await _tap(tester, find.byTooltip('Start Dictation'));
      expect(find.text('Transcribe').hitTestable(), findsOneWidget);
      expect(find.byTooltip('Play Recording').hitTestable(), findsOneWidget);
      expect(find.byTooltip('Remove Recording').hitTestable(), findsOneWidget);
      expect(
        tester
            .widget<FilledButton>(find.widgetWithText(FilledButton, 'Done'))
            .onPressed,
        isNull,
      );
      await _tap(tester, find.byTooltip('Play Recording'));
      expect(find.byTooltip('Pause Recording'), findsOneWidget);
      voice.completeTranscript();
      await tester.pumpAndSettle();
      expect(_text(tester, _expanded), contains('voice text'));
      expect(draft.value.text, _text(tester, _expanded));
      expect(find.text('Done').hitTestable(), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );
}
