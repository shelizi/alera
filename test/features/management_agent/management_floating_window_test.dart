import 'dart:async';

import 'package:alera/src/app/providers.dart';
import 'package:alera/src/features/agent_status/application/agent_status_notification_activation_service.dart';
import 'package:alera/src/features/agent_status/application/agent_status_providers.dart';
import 'package:alera/src/features/keyboard/presentation/keyboard_settings_pane.dart';
import 'package:alera/src/features/management_agent/application/management_anywhere_shortcut.dart';
import 'package:alera/src/features/management_agent/application/management_bot_tabs.dart';
import 'package:alera/src/features/management_agent/application/management_bot_tabs_store.dart';
import 'package:alera/src/features/management_agent/application/management_dock_choice_store.dart';
import 'package:alera/src/features/management_agent/infra/windows_floating_window.dart';
import 'package:alera/src/features/management_agent/presentation/management_agent_dock.dart';
import 'package:alera/src/features/management_agent/presentation/management_anywhere_shortcut_scope.dart';
import 'package:alera/src/features/management_agent/presentation/management_composer_drop_target.dart';
import 'package:alera/src/features/management_agent/presentation/management_floating_providers.dart';
import 'package:alera/src/features/settings/application/settings_repository.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/gestures.dart' show PointerDeviceKind;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_floating_fakes.dart';

const _chat = '00000000-0000-4000-8000-000000000011';

final class _NoTabs implements ManagementBotTabsRepository {
  @override
  Future<ManagementBotTabsRecord> load() async =>
      (tabs: const <ManagementBotTab>[], activeId: null);
  @override
  Future<void> save(ManagementBotTabsRecord record) async {}
}

final class _NoChoice implements ManagementDockChoiceRepository {
  @override
  Future<String?> load() async => null;
  @override
  Future<void> save(String? sessionId) async {}
}

final class _Settings implements SettingsRepository {
  AleraSettings settings = AleraSettings.defaults;
  @override
  Future<AleraSettings> load() async => settings;
  @override
  Future<void> save(AleraSettings settings) async => this.settings = settings;
}

final class _Main implements AgentNotificationWindowActivator {
  int shown = 0;
  @override
  Future<void> showAndFocus() async => shown++;
}

final class _Host implements RuntimeHostClient {
  Map<String, Object?> get _row => {
    'record': {
      'id': _chat,
      'title': 'Scout',
      'provider': 'codex',
      'revision': 1,
      'archived': false,
    },
    'live': {'phase': 'stopped'},
    'canResume': true,
  };

  @override
  Stream<RuntimeHostEvent> get runtimeEvents => const Stream.empty();

  @override
  Future<Object?> runtimeRequest(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]) async => switch (type) {
    'managementAgent.sessions' => {
      'items': [_row],
    },
    'managementAgent.sessionStatus' => _row,
    'managementAgent.sessionHistory' => {'items': [], 'hasMore': false},
    'managementAgent.attention' => {
      'version': 1,
      'pendingCount': 0,
      'pendingSessions': [],
      'results': [],
    },
    'managementAgent.bots' => {'revision': 1, 'bots': [], 'schedules': []},
    'managementAgent.rooms' => {'rooms': []},
    'managementAgent.roomMessages' => {
      'messages': [],
      'hasMore': false,
      'assignments': [],
      'chats': [],
    },
    _ => throw StateError('Unexpected $type'),
  };
}

/// The main window at the left and the floating one at the right.
class _Screen extends ConsumerWidget {
  const _Screen({required this.window});
  final FakeFloatingWindow window;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final tabs = ref.read(managementBotTabsProvider.notifier);
    return Directionality(
      textDirection: TextDirection.ltr,
      child: Row(
        children: [
          Expanded(
            child: MaterialApp(
              home: Scaffold(
                body: Align(
                  alignment: Alignment.bottomLeft,
                  child: ManagementAgentDock(
                    onShowChat: tabs.open,
                    onShowRoom: () => tabs.open(ManagementBotTab.roomId),
                  ),
                ),
              ),
            ),
          ),
          SizedBox(
            width: 420,
            child: ListenableBuilder(
              listenable: window,
              builder: (context, _) => KeyedSubtree(
                key: ValueKey(window.window),
                child: window.content?.call(context) ?? const SizedBox(),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

final _room = find.byKey(const Key('management-room-input'));
final _move = find.byKey(const Key('management-move-window'));
final _keep = find.byKey(const Key('management-keep-on-top'));

void main() {
  late FakeFloatingWindow window;
  late _Main main;
  late ProviderContainer container;

  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 10; i++) {
      await tester.pump(const Duration(milliseconds: 60));
    }
  }

  Future<void> pump(WidgetTester tester, {bool available = true}) async {
    tester.view.physicalSize = const Size(1200, 800);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    window = FakeFloatingWindow(available: available);
    main = _Main();
    container = ProviderContainer(
      overrides: [
        runtimeHostClientProvider.overrideWithValue(_Host()),
        managementBotTabsRepositoryProvider.overrideWithValue(_NoTabs()),
        managementDockChoiceRepositoryProvider.overrideWithValue(_NoChoice()),
        managementFloatingChoiceRepositoryProvider.overrideWithValue(
          FakeFloatingChoice(),
        ),
        managementFloatingWindowHostProvider.overrideWithValue(window),
        agentStatusNotificationWindowActivatorProvider.overrideWithValue(main),
        settingsRepositoryProvider.overrideWithValue(_Settings()),
      ],
    );
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: _Screen(window: window),
      ),
    );
    await settle(tester);
  }

  Future<void> close(WidgetTester tester) async {
    await tester.pumpWidget(const SizedBox());
    container.dispose();
    await tester.pump(const Duration(seconds: 5));
  }

  String draft(WidgetTester tester) =>
      tester.widget<TextField>(_room).controller!.text;

  testWidgets('one conversation moves out and back with its draft', (
    tester,
  ) async {
    await pump(tester);
    await tester.tap(find.byKey(const Key('management-agent-dock')));
    await settle(tester);
    expect(_keep, findsNothing);
    await tester.enterText(_room, 'half written');

    await tester.tap(_move);
    await settle(tester);
    expect(find.byType(ManagementAgentPanel), findsOneWidget);
    expect(_room, findsOneWidget);
    expect(tester.getTopLeft(_room).dx, greaterThan(780));
    expect(draft(tester), 'half written');
    expect(tester.widget<TextField>(_room).focusNode!.hasFocus, isTrue);

    // Written with an input method, one syllable at a time.
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(
        text: 'half written ㄋㄧ',
        selection: TextSelection.collapsed(offset: 15),
        composing: TextRange(start: 13, end: 15),
      ),
    );
    await tester.pump();
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(
        text: 'half written 你',
        selection: TextSelection.collapsed(offset: 14),
      ),
    );
    await settle(tester);
    expect(draft(tester), 'half written 你');

    expect(window.onTop, isTrue);
    await tester.tap(_keep);
    await settle(tester);
    expect(window.onTop, isFalse);
    expect(tester.widget<IconButton>(_keep).isSelected, isFalse);

    // The button of the main window only brings it to the front.
    window.focused = false;
    await tester.tap(find.byKey(const Key('management-agent-dock')));
    await settle(tester);
    expect(window.focused, isTrue);
    expect(find.byType(ManagementAgentPanel), findsOneWidget);

    await tester.tap(_move);
    await settle(tester);
    expect(window.window, isNull);
    expect(main.shown, 1);
    expect(_room, findsOneWidget);
    expect(tester.getTopLeft(_room).dx, lessThan(780));
    expect(draft(tester), 'half written 你');
    await close(tester);
  });

  testWidgets('menus, tooltips and the shortcut work in the window', (
    tester,
  ) async {
    await pump(tester);
    await container.read(managementFloatingPanelProvider).popOut();
    await settle(tester);
    await tester.tap(find.byKey(const Key('management-session-selector')));
    await settle(tester);
    await tester.tap(find.text('Scout').last);
    await settle(tester);
    await tester.tap(find.byTooltip('Session options'));
    await settle(tester);
    expect(tester.getTopLeft(find.text('Rename')).dx, greaterThan(780));
    await tester.tapAt(const Offset(1000, 700));
    await settle(tester);
    expect(find.text('Rename'), findsNothing);

    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: Offset.zero);
    await mouse.moveTo(tester.getCenter(_keep));
    await tester.pump(const Duration(seconds: 2));
    expect(find.text('Keep on Top'), findsOneWidget);
    await mouse.removePointer();

    await tester.tap(find.byType(TextField).last);
    await tester.pump();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.altLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyM);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.altLeft);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await settle(tester);
    expect(window.window, isNull);
    expect(window.log, ['open', 'return', 'close']);
    await close(tester);
  }, variant: TargetPlatformVariant.only(TargetPlatform.windows));

  testWidgets('its title bar closes it and a restart leaves it closed', (
    tester,
  ) async {
    await pump(tester);
    await container.read(managementFloatingPanelProvider).popOut();
    await settle(tester);
    await tester.enterText(_room, 'kept');
    window.closedByPerson();
    await settle(tester);
    expect(find.byType(ManagementAgentPanel), findsNothing);
    await container.read(managementFloatingPanelProvider).toggleAnywhere();
    await settle(tester);
    expect(draft(tester), 'kept');
    // Alera quits while it is open.
    await close(tester);
    expect(tester.takeException(), isNull);
  });

  testWidgets('without second windows there is no button', (tester) async {
    await pump(tester, available: false);
    await tester.tap(find.byKey(const Key('management-agent-dock')));
    await settle(tester);
    expect(_room, findsOneWidget);
    expect(_move, findsNothing);
    await close(tester);
  });

  testWidgets('files dropped on the window are attached there only', (
    tester,
  ) async {
    final drops = StreamController<ManagementWindowDrop>.broadcast();
    addTearDown(drops.close);
    final editor = _Editor();
    await tester.pumpWidget(
      MaterialApp(
        home: Align(
          alignment: Alignment.bottomCenter,
          child: Builder(
            builder: (context) => managementWindowComposerDropTarget(
              context,
              editor,
              const ColoredBox(
                color: Colors.black,
                child: SizedBox(width: 300, height: 100),
              ),
              drops.stream,
            ),
          ),
        ),
      ),
    );
    final ratio = tester.view.devicePixelRatio;
    final on = tester.getCenter(find.byType(ColoredBox).last) * ratio;
    final view = tester.view.viewId;
    drops
      ..add((viewId: view + 1, point: on, paths: ['other window']))
      ..add((viewId: view, point: const Offset(5, 5), paths: ['beside']))
      ..add((viewId: view, point: on, paths: [r'C:\圖.png']));
    await tester.pump();
    expect(editor.attached.map((file) => file.path), [r'C:\圖.png']);
  });

  testWidgets('the settings say that another program has the shortcut', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(1200, 3000);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final port = FakeSystemShortcuts()..taken = true;
    final shortcut = ManagementAnywhereShortcut(port);
    final settings = ProviderContainer(
      overrides: [
        settingsRepositoryProvider.overrideWithValue(_Settings()),
        managementFloatingWindowHostProvider.overrideWithValue(
          FakeFloatingWindow(),
        ),
        managementAnywhereShortcutProvider.overrideWithValue(shortcut),
      ],
    );
    addTearDown(settings.dispose);
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: settings,
        child: const MaterialApp(
          home: ManagementAnywhereShortcutScope(
            child: Scaffold(
              body: SingleChildScrollView(child: KeyboardSettingsPane()),
            ),
          ),
        ),
      ),
    );
    await settle(tester);
    final taken = find.text(
      'Used by another program or the other Alera app. It still works in Alera.',
    );
    expect(taken, findsOneWidget);
    expect(find.text('Ctrl+Alt+M'), findsNWidgets(2));

    port.taken = false;
    tester.binding
      ..handleAppLifecycleStateChanged(AppLifecycleState.inactive)
      ..handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    await settle(tester);
    expect(taken, findsNothing);
    expect(find.text('Ctrl+Alt+M'), findsNWidgets(2));

    await settings
        .read(settingsControllerProvider.notifier)
        .setActionBindings(.toggleManagementAgentAnywhere, const []);
    await settle(tester);
    expect(port.log.last, 'release');
    await tester.pumpWidget(const SizedBox());
  }, variant: TargetPlatformVariant.only(TargetPlatform.windows));
}

final class _Editor implements ManagementComposerEditor {
  final attached = <ManagementAttachment>[];
  @override
  bool get editable => true;
  @override
  bool get attachable => true;
  @override
  void attach(List<ManagementAttachment> files) => attached.addAll(files);
  @override
  void edit(TextEditingValue Function(TextEditingValue draft) change) {}
}
