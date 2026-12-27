import 'dart:io';

import 'package:alera/src/features/keyboard/application/keybinding_resolver.dart';
import 'package:alera/src/features/keyboard/domain/key_chord.dart';
import 'package:alera/src/features/keyboard/domain/keyboard_action.dart';
import 'package:alera/src/features/keyboard/domain/keyboard_shortcut_settings.dart';
import 'package:alera/src/features/management_agent/application/management_anywhere_shortcut.dart';
import 'package:alera/src/features/management_agent/application/management_floating_choice_store.dart';
import 'package:alera/src/features/management_agent/application/management_floating_panel.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_floating_fakes.dart';

final class _Dock implements ManagementDockPort {
  @override
  bool isOpen = false;
  @override
  void open({bool typing = false}) => isOpen = true;
  @override
  void hide() => isOpen = false;
}

KeyChord _chord(String value) =>
    (KeyChord.parse(value) as KeyChordParseSuccess).chord;

void main() {
  group('the window', () {
    late FakeFloatingWindow host;
    late FakeFloatingChoice store;
    late _Dock dock;
    late int mainShown;

    ManagementFloatingPanel panel() {
      final panel = ManagementFloatingPanel(
        host: host,
        store: store,
        dock: dock,
        content: (_) => const SizedBox(),
        drawn: () async {},
        showMainWindow: () async => mainShown++,
        watchPlaceEvery: const Duration(milliseconds: 5),
      );
      addTearDown(panel.dispose);
      return panel;
    }

    setUp(() {
      host = FakeFloatingWindow();
      store = FakeFloatingChoice();
      dock = _Dock();
      mainShown = 0;
    });

    test('moves out of the main window and back, never in both', () async {
      dock.isOpen = true;
      final floating = panel();
      await floating.popOut();
      expect(dock.isOpen, isFalse);
      expect(floating.isOpen, isTrue);
      expect(host.onTop, isTrue);
      await pumpEventQueue();
      expect(store.choice.floats, isTrue);
      await floating.popOut();
      expect(host.log, ['open']);

      await floating.moveToDock();
      expect(floating.isOpen, isFalse);
      expect(floating.showsContent, isFalse);
      expect(dock.isOpen, isTrue);
      expect(mainShown, 1);
      await pumpEventQueue();
      expect(store.choice.floats, isFalse);
    });

    test('the shortcut in Alera opens it where it was last', () async {
      final floating = panel();
      await floating.toggle();
      expect(dock.isOpen, isTrue);
      await floating.toggle();
      expect(dock.isOpen, isFalse);

      await floating.popOut();
      host.focused = false;
      await floating.toggle();
      expect(host.log, ['open', 'focus']);
      await floating.toggle();
      expect(host.log, ['open', 'focus', 'return', 'close']);
      await floating.toggle();
      expect(floating.isOpen, isTrue);
      expect(dock.isOpen, isFalse);
    });

    test('the shortcut of any program always uses the window', () async {
      dock.isOpen = true;
      final floating = panel();
      await floating.toggleAnywhere();
      expect(dock.isOpen, isFalse);
      expect(floating.isOpen, isTrue);
      host.focused = false;
      await floating.toggleAnywhere();
      expect(host.focused, isTrue);
      await floating.toggleAnywhere();
      expect(host.log, ['open', 'focus', 'return', 'close']);
    });

    test('one press means where Alera is', () async {
      final floating = panel();
      // The same keys, reported by Windows with Alera in front.
      await floating.shortcutPressed(inAlera: true);
      expect(dock.isOpen, isTrue);
      expect(floating.isOpen, isFalse);
      await floating.shortcutPressed(inAlera: false);
      expect(dock.isOpen, isFalse);
      expect(floating.isOpen, isTrue);
    });

    test('two quick presses open and close it', () async {
      final floating = panel();
      final first = floating.toggleAnywhere();
      await floating.toggleAnywhere();
      await first;
      expect(host.log, ['open', 'return', 'close']);
    });

    test('its place, its layer and that it floats are remembered', () async {
      final floating = panel();
      await floating.popOut();
      await floating.setKeepOnTop(false);
      expect(host.onTop, isFalse);
      host.at = const Rect.fromLTWH(10, 20, 500, 600);
      await Future<void>.delayed(const Duration(milliseconds: 40));
      expect(store.choice.place, host.at);
      host.closedByPerson();
      expect(floating.isOpen, isFalse);
      expect(floating.showsContent, isFalse);

      // It opens only when asked for, also after a restart.
      host.log.clear();
      final again = panel();
      await Future<void>.delayed(const Duration(milliseconds: 20));
      expect(host.log, isEmpty);
      await again.toggle();
      expect(host.at, const Rect.fromLTWH(10, 20, 500, 600));
      expect(host.onTop, isFalse);
    });

    test('a window that does not open gives the panel back', () async {
      dock.isOpen = true;
      host.fails = true;
      final floating = panel();
      await floating.popOut();
      expect(floating.isOpen, isFalse);
      expect(dock.isOpen, isTrue);
      expect(store.choice.floats, isFalse);
      host.fails = false;
      await floating.popOut();
      expect(floating.isOpen, isTrue);
    });

    test('without second windows only the dock is used', () async {
      host = FakeFloatingWindow(available: false);
      store.choice = (floats: true, keepOnTop: true, place: null);
      final floating = panel();
      await floating.toggleAnywhere();
      expect(dock.isOpen, isFalse);
      await floating.popOut();
      expect(host.log, isEmpty);
      await floating.toggle();
      expect(dock.isOpen, isTrue);
    });
  });

  test('it opens at the right of the screen of Alera and stays in view', () {
    final screens = <ManagementScreen>[
      (area: const Rect.fromLTWH(0, 0, 1920, 1040), scale: 1),
      (area: const Rect.fromLTWH(1920, 0, 3840, 2080), scale: 2),
    ];
    Rect place({Rect? last, Rect? main}) =>
        managementFloatingPlace(last: last, main: main, screens: screens);

    expect(
      place(main: const Rect.fromLTWH(100, 100, 800, 600)),
      const Rect.fromLTWH(1500, 160, 420, 720),
    );
    expect(
      place(main: const Rect.fromLTWH(2500, 100, 1600, 1200)),
      const Rect.fromLTWH(4920, 320, 840, 1440),
    );
    const last = Rect.fromLTWH(2000, 40, 500, 700);
    expect(place(last: last), last);
    // That screen is gone.
    final moved = place(last: const Rect.fromLTWH(9000, 40, 500, 700));
    expect(
      screens.any(
        (screen) => screen.area.expandToInclude(moved) == screen.area,
      ),
      isTrue,
    );
    expect(moved.size, const Size(500, 700));
    expect(
      managementFloatingPlace(last: null, main: null, screens: const []).width,
      420,
    );
  });

  test('what is remembered survives a restart', () async {
    final folder = await Directory.systemTemp.createTemp('bot-window');
    addTearDown(() => folder.delete(recursive: true));
    final disk = ManagementFloatingChoiceStore(() async => folder);
    expect(await disk.load(), managementFloatingDefaults);
    const choice = (
      floats: true,
      keepOnTop: false,
      place: Rect.fromLTWH(-8, 20, 400, 700),
    );
    await disk.save(choice);
    expect(await disk.load(), choice);
    final file = folder.listSync().single as File;
    await file.writeAsString('{"version":1,"place":[1,2,0,"x"]}');
    expect(await disk.load(), managementFloatingDefaults);
    await file.writeAsString('{"version":2}');
    await expectLater(disk.load(), throwsFormatException);
  });

  group('the shortcut of any program', () {
    late FakeSystemShortcuts port;
    late ManagementAnywhereShortcut shortcut;
    setUp(() {
      port = FakeSystemShortcuts();
      shortcut = ManagementAnywhereShortcut(port);
      addTearDown(shortcut.dispose);
    });

    test('is changed, cleared and given back', () async {
      await shortcut.use(_chord('Mod+Alt+M'));
      expect(shortcut.state, ManagementAnywhereState.working);
      // Other settings changed.
      await shortcut.use(_chord('Mod+Alt+M'));
      await shortcut.cameToFront();
      expect(port.log, ['3+77']);
      await shortcut.use(_chord('Ctrl+Shift+F9'));
      expect(port.log, ['3+77', 'release', '6+120']);
      await shortcut.use(null);
      expect(shortcut.state, ManagementAnywhereState.off);
      await shortcut.stop();
      expect(port.log.last, 'release');
      expect(port.log.where((line) => line == 'release'), hasLength(2));
    });

    test('says that it is taken and is tried again', () async {
      port.taken = true;
      var told = 0;
      shortcut.addListener(() => told++);
      await shortcut.use(_chord('Mod+Alt+M'));
      expect(shortcut.state, ManagementAnywhereState.taken);
      await shortcut.cameToFront();
      expect(shortcut.state, ManagementAnywhereState.taken);
      expect(told, 1);
      port.taken = false;
      await shortcut.cameToFront();
      expect(shortcut.state, ManagementAnywhereState.working);
      expect(port.log, ['3+77 taken', '3+77 taken', '3+77']);
    });

    test('a refused change is tried again when it changes', () async {
      port.taken = true;
      await shortcut.use(_chord('Mod+Alt+M'));
      port.taken = false;
      await shortcut.use(_chord('Mod+Alt+K'));
      expect(shortcut.state, ManagementAnywhereState.working);
      expect(port.log, ['3+77 taken', '3+75']);
    });

    test('keys have the numbers of Windows', () {
      int? key(String value) => systemShortcutOf(_chord(value))?.key;
      expect(key('Ctrl+Z'), 0x5a);
      expect(key('Ctrl+0'), 0x30);
      expect(key('F1'), 0x70);
      expect(key('F12'), 0x7b);
      expect(key('Alt+Backquote'), 0xc0);
      expect(systemShortcutOf(_chord('Meta+Shift+Space')), (
        modifiers: 0xc,
        key: 0x20,
      ));
      expect(
        systemShortcutOf(
          const KeyChord(trigger: LogicalKeyboardKey.escape, control: true),
        ),
        isNull,
      );
    });
  });

  test('the same keys open it in Alera and in any program', () {
    const id = KeyboardActionId.toggleManagementAgentAnywhere;
    final definition = keybindingDefinitionsById[id]!;
    for (final platform in KeyboardPlatform.values) {
      final windows = platform == KeyboardPlatform.windows;
      final resolver = KeybindingResolver(
        settings: KeyboardShortcutSettings.defaults,
        platform: platform,
      );
      expect(definition.availableOn(platform), windows);
      expect(resolver.effectiveChords(id), windows ? hasLength(1) : isEmpty);
      expect(
        resolver
            .resolveAction(
              const KeyDownEvent(
                physicalKey: PhysicalKeyboardKey.keyM,
                logicalKey: LogicalKeyboardKey.keyM,
                timeStamp: Duration.zero,
              ),
              const KeyModifierState(control: true, alt: true),
            )
            ?.id,
        KeyboardActionId.toggleManagementAgent,
      );
      for (final one in [id, KeyboardActionId.toggleManagementAgent]) {
        for (final chord in resolver.effectiveChords(one)) {
          expect(resolver.findConflict(chord, excluding: one), isNull);
          expect(
            resolver.findConflict(chord, excluding: .toggleSidebar),
            isNotNull,
          );
        }
      }
    }
    // Command+Option+M minimizes every window of macOS.
    expect(
      KeybindingResolver(
        settings: KeyboardShortcutSettings.defaults,
        platform: .macos,
      ).effectiveChords(.toggleManagementAgent).single,
      _chord('Ctrl+Alt+M'),
    );
  });
}
