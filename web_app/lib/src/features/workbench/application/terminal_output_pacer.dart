import 'dart:async';

import 'package:alera_mobile/remote_client.dart';

/// Hands output on at most every [interval], because each time costs a frame of
/// the whole page. The first output after a pause is not held back, and neither
/// is the first one after a key.
///
/// Uses timers and no frames: a hidden page draws none, and what waits for one
/// would pile up.
class TerminalOutputPacer(
  final void Function(MobileTerminalOutputEvent event) _write,
) {
  static const interval = Duration(milliseconds: 50);

  /// Hands on at once from here. A hidden page may run its timers only once a
  /// minute.
  static const maxPendingBytes = 256 * 1024;

  final _pending = <MobileTerminalOutputEvent>[];
  int _pendingBytes = 0;
  bool _keyPressed = false;

  /// Runs since output was last handed on, for one [interval].
  Timer? _rest;

  void add(MobileTerminalOutputEvent event) {
    if (event.replacesScrollback) {
      // It already holds everything that came before it.
      _pending.clear();
      _pendingBytes = 0;
    }
    _pending.add(event);
    _pendingBytes += event.data.length;
    if (_rest == null || _keyPressed || _pendingBytes >= maxPendingBytes) {
      _flush();
    }
  }

  /// The next output is probably the echo of a key.
  void keyPressed() => _keyPressed = true;

  void _flush() {
    _keyPressed = false;
    _rest?.cancel();
    _rest = Timer(interval, () {
      _rest = null;
      if (_pending.isNotEmpty) _flush();
    });
    final events = [..._pending];
    _pending.clear();
    _pendingBytes = 0;
    events.forEach(_write);
  }

  /// Drops what was not handed on yet.
  void clear() {
    _rest?.cancel();
    _rest = null;
    _pending.clear();
    _pendingBytes = 0;
    _keyPressed = false;
  }
}
