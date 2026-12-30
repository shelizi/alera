import 'dart:async';

import 'package:flutter/foundation.dart';

/// Shared 100 ms cadence for chat text reveal, progress animations, and active
/// polling. The timer runs only while at least one listener is attached.
final class ManagementChatCadence {
  ManagementChatCadence._();

  static final instance = ManagementChatCadence._();
  static const step = Duration(milliseconds: 100);

  final _listeners = <VoidCallback>{};
  Timer? _timer;
  int _tick = 0;

  int get tick => _tick;
  bool get hasListeners => _listeners.isNotEmpty;

  void addListener(VoidCallback listener) {
    _listeners.add(listener);
    _timer ??= Timer.periodic(step, (_) {
      _tick++;
      for (final listener in List.of(_listeners)) {
        if (_listeners.contains(listener)) listener();
      }
    });
  }

  void removeListener(VoidCallback listener) {
    _listeners.remove(listener);
    if (_listeners.isNotEmpty) return;
    _timer?.cancel();
    _timer = null;
  }
}
