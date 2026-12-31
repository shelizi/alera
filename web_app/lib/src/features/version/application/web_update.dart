import 'dart:async';

import 'package:alera_web/src/features/version/application/page_work.dart';
import 'package:alera_web/src/features/version/application/web_update_ports.dart';
import 'package:flutter/widgets.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'web_update.g.dart';

/// When the newer build on the server was made, or null while the page knows of
/// none. It looks on opening, on coming back and now and then while visible,
/// and reloads by itself only a hidden page that has nothing going on.
@Riverpod(keepAlive: true)
class WebUpdate extends _$WebUpdate {
  static const checkEvery = Duration(minutes: 15);

  /// Lets what was just put aside settle before the page is taken away.
  static const settle = Duration(seconds: 2);

  Timer? _periodic;
  Timer? _settling;
  bool _hidden = false;
  Future<void>? _checking;

  @override
  DateTime? build() {
    final lifecycle = AppLifecycleListener(onHide: _hide, onShow: _show);
    ref.onDispose(() {
      lifecycle.dispose();
      _periodic?.cancel();
      _settling?.cancel();
    });
    final shown = WidgetsBinding.instance.lifecycleState;
    _hidden = shown == .hidden || shown == .paused;
    if (!_hidden) _watch();
    unawaited(Future.microtask(check));
    return null;
  }

  void _watch() {
    _periodic?.cancel();
    _periodic = Timer.periodic(checkEvery, (_) => unawaited(check()));
  }

  void _show() {
    _hidden = false;
    _settling?.cancel();
    _watch();
    unawaited(check());
  }

  void _hide() {
    _hidden = true;
    _periodic?.cancel();
    _updateUnseen();
  }

  /// Offline, or a server that does not say, changes nothing.
  Future<void> check() => _checking ??= _check().whenComplete(() {
    _checking = null;
  });

  Future<void> _check() async {
    // A development build cannot tell whether the server has another one.
    if (!ref.mounted || ref.read(pageBuildProvider).builtAt == null) return;
    final DateTime? served;
    try {
      served = await ref.read(servedBuildReaderProvider)();
    } on Object {
      return;
    }
    if (!ref.mounted || served == null) return;
    state = ref.read(pageBuildProvider).isSameAs(served)! ? null : served;
    if (_hidden) _updateUnseen();
  }

  void _updateUnseen() {
    if (!_mayReload()) return;
    _settling?.cancel();
    _settling = Timer(settle, () => unawaited(_reloadUnseen()));
  }

  /// One try per served build: a page that is still old after it, such as
  /// during a deployment, only shows the notice.
  bool _mayReload() {
    final newer = state;
    return _hidden &&
        newer != null &&
        ref.read(updateAttemptsProvider).tried != newer.toIso8601String() &&
        !ref.read(pageWorkProvider).busy;
  }

  Future<void> _reloadUnseen() async {
    // Reloading without a server would leave the browser's error page.
    final DateTime? served;
    try {
      served = await ref.read(servedBuildReaderProvider)();
    } on Object {
      return;
    }
    if (!ref.mounted || served == null || served != state) return;
    if (!_mayReload()) return;
    if (ref.read(updateAttemptsProvider).keep(served.toIso8601String())) {
      reload();
    }
  }

  void reload() => ref.read(pageReloadProvider)();
}
