import 'dart:async';

/// Keeps the phone awake while something short goes on. A phone that sleeps
/// is woken by a message, but not for as long as it takes to read it.
class AwakeHold {
  AwakeHold(this._hold);

  static const _longest = Duration(seconds: 45);

  final Future<void> Function(Duration time) _hold;
  int _held = 0;

  Future<T> during<T>(Future<T> Function() action) async {
    if (_held++ == 0) unawaited(_hold(_longest));
    try {
      return await action();
    } finally {
      if (--_held == 0) unawaited(_hold(Duration.zero));
    }
  }
}
