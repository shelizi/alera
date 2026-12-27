import 'package:alera/src/features/keyboard/domain/key_chord.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:logging/logging.dart';

/// A key with its modifiers, in the numbers of Windows.
typedef SystemShortcut = ({int modifiers, int key});

abstract interface class SystemShortcutPort {
  /// False when Windows refuses it, because another program has it.
  Future<bool> register(SystemShortcut shortcut);
  Future<void> release();
}

enum ManagementAnywhereState {
  off,
  working,

  /// Another program has the shortcut, maybe the other Alera app. It still
  /// works while a window of Alera is in front.
  taken,

  /// Windows has no such shortcut.
  unsupported,
}

/// Holds the one shortcut that opens the management agent from any program.
class ManagementAnywhereShortcut extends ChangeNotifier {
  ManagementAnywhereShortcut(this._port);

  final SystemShortcutPort _port;
  KeyChord? _wanted;
  ManagementAnywhereState _state = .off;
  Future<void> _steps = Future.value();
  bool _disposed = false;

  ManagementAnywhereState get state => _state;

  /// Null when it was cleared.
  Future<void> use(KeyChord? chord) {
    if (chord == _wanted) return _steps;
    _wanted = chord;
    return _step(_apply);
  }

  /// Another program may have given the shortcut back meanwhile.
  Future<void> cameToFront() => _step(() async {
    if (_state == .taken) await _apply();
  });

  Future<void> stop() => use(null);

  Future<void> _apply() async {
    if (_state == .working) await _port.release();
    final chord = _wanted;
    final shortcut = chord == null ? null : systemShortcutOf(chord);
    if (shortcut == null) return _set(chord == null ? .off : .unsupported);
    final accepted = await _port.register(shortcut);
    _set(accepted ? .working : .taken);
  }

  void _set(ManagementAnywhereState state) {
    if (state == _state) return;
    _state = state;
    if (!_disposed) notifyListeners();
  }

  Future<void> _step(Future<void> Function() action) =>
      _steps = _steps.then((_) async {
        try {
          await action();
        } catch (error) {
          Logger('AleraAnywhereShortcut')
              .warning('The shortcut was not changed: ${error.runtimeType}');
        }
      });

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }
}

/// Null for a key without a fixed number, or without a modifier.
SystemShortcut? systemShortcutOf(KeyChord chord) {
  final key = _virtualKey(chord.trigger);
  final function = key != null && key >= 0x70 && key <= 0x7b;
  if (key == null || !(chord.hasModifier || function)) return null;
  return (
    modifiers:
        (chord.alt ? 0x1 : 0) |
        (chord.control || chord.useMod ? 0x2 : 0) |
        (chord.shift ? 0x4 : 0) |
        (chord.meta ? 0x8 : 0),
    key: key,
  );
}

int? _virtualKey(LogicalKeyboardKey key) {
  final id = key.keyId;
  // Letters and digits have the number of their character.
  if (id >= 0x61 && id <= 0x7a) return id - 0x20;
  if (id >= 0x30 && id <= 0x39) return id;
  final f1 = LogicalKeyboardKey.f1.keyId;
  if (id >= f1 && id <= LogicalKeyboardKey.f12.keyId) return 0x70 + id - f1;
  return _otherKeys[key];
}

final _otherKeys = {
  LogicalKeyboardKey.backspace: 0x08,
  LogicalKeyboardKey.tab: 0x09,
  LogicalKeyboardKey.enter: 0x0d,
  LogicalKeyboardKey.space: 0x20,
  LogicalKeyboardKey.pageUp: 0x21,
  LogicalKeyboardKey.pageDown: 0x22,
  LogicalKeyboardKey.end: 0x23,
  LogicalKeyboardKey.home: 0x24,
  LogicalKeyboardKey.arrowLeft: 0x25,
  LogicalKeyboardKey.arrowUp: 0x26,
  LogicalKeyboardKey.arrowRight: 0x27,
  LogicalKeyboardKey.arrowDown: 0x28,
  LogicalKeyboardKey.insert: 0x2d,
  LogicalKeyboardKey.delete: 0x2e,
  LogicalKeyboardKey.semicolon: 0xba,
  LogicalKeyboardKey.equal: 0xbb,
  LogicalKeyboardKey.comma: 0xbc,
  LogicalKeyboardKey.minus: 0xbd,
  LogicalKeyboardKey.period: 0xbe,
  LogicalKeyboardKey.slash: 0xbf,
  LogicalKeyboardKey.backquote: 0xc0,
  LogicalKeyboardKey.bracketLeft: 0xdb,
  LogicalKeyboardKey.backslash: 0xdc,
  LogicalKeyboardKey.bracketRight: 0xdd,
  LogicalKeyboardKey.quote: 0xde,
};
