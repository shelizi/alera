import 'package:alera/src/features/keyboard/application/keybinding_resolver.dart';
import 'package:alera/src/features/keyboard/domain/key_chord.dart';
import 'package:alera/src/features/keyboard/domain/keyboard_action.dart';
import 'package:alera/src/features/keyboard/domain/keyboard_shortcut_settings.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

KeyDownEvent _down(LogicalKeyboardKey key) {
  return KeyDownEvent(physicalKey: .keyT, logicalKey: key, timeStamp: .zero);
}

void main() {
  group('registry integrity', () {
    test('every default binding parses', () {
      for (final definition in keybindingDefinitions) {
        for (final platform in KeyboardPlatform.values) {
          for (final binding in definition.defaultBindings.forPlatform(
            platform,
          )) {
            expect(
              KeyChord.parse(binding),
              isA<KeyChordParseSuccess>(),
              reason: '${definition.id.name} -> "$binding" on ${platform.name}',
            );
          }
        }
      }
    });

    test('no two actions share a default chord on any platform', () {
      for (final platform in KeyboardPlatform.values) {
        final resolver = KeybindingResolver(
          settings: .defaults,
          platform: platform,
        );
        final seen = <KeyChord, KeyboardActionId>{};
        for (final definition in keybindingDefinitions) {
          // One key for the same thing inside of Alera and in any program.
          if (definition.sameKeysAs case final same?) {
            expect(
              resolver.effectiveChords(same),
              containsAll(resolver.effectiveChords(definition.id)),
            );
            continue;
          }
          for (final chord in resolver.effectiveChords(definition.id)) {
            final previous = seen[chord];
            expect(
              previous,
              isNull,
              reason:
                  'on ${platform.name} ${definition.id.name} and '
                  '${previous?.name} both bind ${chord.toCanonicalString()}',
            );
            seen[chord] = definition.id;
          }
        }
      }
    });
  });

  group('effectiveChords', () {
    test('falls back to the platform default', () {
      final resolver = KeybindingResolver(
        settings: .defaults,
        platform: .macos,
      );
      expect(
        resolver.effectiveChords(.newTerminalTab).single.toCanonicalString(),
        'Mod+T',
      );
    });

    test('reload document defaults to F5', () {
      final resolver = KeybindingResolver(
        settings: .defaults,
        platform: .windows,
      );
      expect(
        resolver.effectiveChords(.reloadDocument).single.toCanonicalString(),
        'F5',
      );
    });

    test('uses the user override when present', () {
      final settings = KeyboardShortcutSettings.defaults.copyWithOverride(
        .newTerminalTab,
        <String>['Mod+Shift+T'],
      );
      final resolver = KeybindingResolver(settings: settings, platform: .linux);
      expect(
        resolver.effectiveChords(.newTerminalTab).single.toCanonicalString(),
        'Mod+Shift+T',
      );
    });

    test('returns empty for a disabled action', () {
      final settings = KeyboardShortcutSettings.defaults.copyWithOverride(
        .newTerminalTab,
        const <String>[],
      );
      final resolver = KeybindingResolver(settings: settings, platform: .linux);
      expect(resolver.effectiveChords(.newTerminalTab), isEmpty);
    });

    test('uses platform-correct worktree navigation defaults', () {
      final macResolver = KeybindingResolver(
        settings: .defaults,
        platform: .macos,
      );
      final desktopResolver = KeybindingResolver(
        settings: .defaults,
        platform: .windows,
      );

      expect(
        macResolver.effectiveChords(.navigateBack).single.toCanonicalString(),
        'Mod+BracketLeft',
      );
      expect(
        desktopResolver
            .effectiveChords(.navigateForward)
            .single
            .toCanonicalString(),
        'Alt+ArrowRight',
      );
    });

    test('uses standard editor navigation defaults on every platform', () {
      for (final platform in KeyboardPlatform.values) {
        final resolver = KeybindingResolver(
          settings: .defaults,
          platform: platform,
        );
        expect(
          resolver.effectiveChords(.goToDefinition).single.toCanonicalString(),
          'F12',
        );
        expect(
          resolver.effectiveChords(.findReferences).single.toCanonicalString(),
          'Shift+F12',
        );
      }
    });
  });

  test('worktree navigation remains terminal-first safe', () {
    expect(
      keybindingDefinitionsById[KeyboardActionId.navigateBack]!.allowInTerminal,
      isFalse,
    );
    expect(
      keybindingDefinitionsById[KeyboardActionId.navigateForward]!
          .allowInTerminal,
      isFalse,
    );
  });

  test(
    'quick open and command palette have distinct terminal-safe defaults',
    () {
      final resolver = KeybindingResolver(
        settings: .defaults,
        platform: .macos,
      );

      expect(
        resolver.effectiveChords(.openQuickOpen).single.toCanonicalString(),
        'Mod+P',
      );
      expect(
        resolver
            .effectiveChords(.openCommandPalette)
            .single
            .toCanonicalString(),
        'Mod+Shift+P',
      );
      expect(
        keybindingDefinitionsById[KeyboardActionId.openQuickOpen]!
            .allowInTerminal,
        isTrue,
      );
      expect(
        keybindingDefinitionsById[KeyboardActionId.openCommandPalette]!
            .allowInTerminal,
        isTrue,
      );
    },
  );

  group('resolveAction', () {
    test('routes Mod+F through the focused group chat command', () {
      final resolver = KeybindingResolver(
        settings: .defaults,
        platform: .windows,
      );
      expect(
        resolver
            .resolveAction(_down(.keyF), const KeyModifierState(control: true))
            ?.id,
        KeyboardActionId.findInRoom,
      );
      expect(
        keybindingDefinitionsById[KeyboardActionId.findInRoom]!.sameKeysAs,
        KeyboardActionId.findInTerminal,
      );
    });

    test('matches the right action on macOS', () {
      final resolver = KeybindingResolver(
        settings: .defaults,
        platform: .macos,
      );
      final resolved = resolver.resolveAction(
        _down(.keyT),
        const KeyModifierState(meta: true),
      );
      expect(resolved?.id, KeyboardActionId.newTerminalTab);
    });

    test('does not match when a modifier is missing', () {
      final resolver = KeybindingResolver(
        settings: .defaults,
        platform: .macos,
      );
      final resolved = resolver.resolveAction(
        _down(.keyT),
        const KeyModifierState(),
      );
      expect(resolved, isNull);
    });

    test('resolves F12 language navigation actions', () {
      final resolver = KeybindingResolver(
        settings: .defaults,
        platform: .windows,
      );
      expect(
        resolver.resolveAction(_down(.f12), const KeyModifierState())?.id,
        KeyboardActionId.goToDefinition,
      );
      expect(
        resolver
            .resolveAction(_down(.f12), const KeyModifierState(shift: true))
            ?.id,
        KeyboardActionId.findReferences,
      );
    });

    test('ignores a disabled binding', () {
      final settings = KeyboardShortcutSettings.defaults.copyWithOverride(
        .newTerminalTab,
        const <String>[],
      );
      final resolver = KeybindingResolver(settings: settings, platform: .macos);
      final resolved = resolver.resolveAction(
        _down(.keyT),
        const KeyModifierState(meta: true),
      );
      expect(resolved, isNull);
    });
  });

  group('findConflict', () {
    test('detects a chord already used by another action', () {
      final resolver = KeybindingResolver(
        settings: .defaults,
        platform: .macos,
      );
      // Mod+T belongs to newTerminalTab; assigning it to closeTab conflicts.
      final chord = (KeyChord.parse('Mod+T') as KeyChordParseSuccess).chord;
      expect(
        resolver.findConflict(chord, excluding: .closeTab),
        KeyboardActionId.newTerminalTab,
      );
    });

    test('excludes the action being edited', () {
      final resolver = KeybindingResolver(
        settings: .defaults,
        platform: .macos,
      );
      final chord = (KeyChord.parse('Mod+T') as KeyChordParseSuccess).chord;
      expect(resolver.findConflict(chord, excluding: .newTerminalTab), isNull);
    });

    test('returns null for a free chord', () {
      final resolver = KeybindingResolver(
        settings: .defaults,
        platform: .macos,
      );
      final chord =
          (KeyChord.parse('Mod+Shift+J') as KeyChordParseSuccess).chord;
      expect(resolver.findConflict(chord, excluding: .closeTab), isNull);
    });
  });
}
