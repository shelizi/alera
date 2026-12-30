import 'dart:async';

import 'package:flutter/widgets.dart';

mixin MobileCurrentScopeGuard<T extends StatefulWidget> on State<T> {
  static const _interval = Duration(milliseconds: 400);

  Timer? _timer;
  bool _retired = false;
  bool Function()? _isCurrent;
  VoidCallback? _onScopeLost;

  bool get currentScopeRetired => _retired;

  void watchCurrentScope({
    required bool Function() isCurrent,
    required VoidCallback onScopeLost,
  }) {
    assert(_timer == null);
    _isCurrent = isCurrent;
    _onScopeLost = onScopeLost;
    _timer = Timer.periodic(_interval, (_) => checkCurrentScope());
  }

  void checkCurrentScope() {
    if (!mounted || _retired || (_isCurrent?.call() ?? true)) return;
    _retired = true;
    _timer?.cancel();
    _onScopeLost?.call();
  }

  void stopWatchingCurrentScope() {
    _retired = true;
    _timer?.cancel();
  }

  @override
  void dispose() {
    stopWatchingCurrentScope();
    super.dispose();
  }
}
