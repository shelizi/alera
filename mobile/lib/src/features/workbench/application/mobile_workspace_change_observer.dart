import 'dart:async';

import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter/widgets.dart';
import 'package:uuid/uuid.dart';

/// Scoped invalidations, with a native Host subscription only while visible.
/// Legacy Hosts retain passive notifications and manual refresh, not polling.
class MobileWorkspaceChangeObserver with WidgetsBindingObserver {
  MobileWorkspaceChangeObserver({
    required this.onChanged,
    this.filenamesOnly = false,
  }) {
    final binding = WidgetsBinding.instance;
    _foreground = _isForeground(binding.lifecycleState);
    binding.addObserver(this);
  }

  final void Function() onChanged;
  final bool filenamesOnly;
  MobileRuntimeClient? _source;
  String? _workspace;
  StreamSubscription<MobileRuntimeEvent>? _subscription;
  Timer? _quiet;
  Timer? _deadline;
  Timer? _retry;
  int _generation = 0;
  int _watchGeneration = 0;
  int _attempts = 0;
  String? _watchId;
  bool _visible = false;
  bool _foreground = true;

  bool get _active => _visible && _foreground;

  static bool _isForeground(AppLifecycleState? state) =>
      state == null ||
      state == AppLifecycleState.resumed ||
      state == AppLifecycleState.inactive;

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    final foreground = _isForeground(state);
    if (_foreground == foreground) return;
    _foreground = foreground;
    _releaseWatch();
    _attempts = 0;
    _syncWatch();
  }

  void bind(
    MobileRuntimeClient? source,
    String workspace, {
    bool active = true,
  }) {
    final changed = !identical(source, _source) || workspace != _workspace;
    if (!changed && active == _visible) return;
    if (changed) {
      _retire();
      _source = source;
      _workspace = workspace;
      if (source != null) _listen(source, workspace);
    } else {
      _releaseWatch();
    }
    _visible = active;
    _attempts = 0;
    _syncWatch();
  }

  void _listen(MobileRuntimeClient source, String workspace) {
    final generation = _generation;
    try {
      _subscription = source.events.listen(
        (event) {
          if (generation != _generation ||
              event.name != 'workspaceFilesChanged' ||
              event.payload['workspaceId'] != workspace) {
            return;
          }
          if (event.payload['watchStopped'] == true) {
            _releaseWatch();
            _scheduleRetry();
          } else if (filenamesOnly &&
              event.payload['filenamesChanged'] == false) {
            return;
          }
          _queueRefresh();
        },
        onError: (Object _, StackTrace _) {
          // The connection controller owns reconnect and source retirement.
        },
      );
    } on NoSuchMethodError {
      // Older injected request-only adapters need no event stream.
    } on UnsupportedError {
      // Manual refresh remains available.
    }
  }

  void _queueRefresh() {
    _quiet?.cancel();
    _quiet = Timer(const Duration(milliseconds: 120), _flush);
    _deadline ??= Timer(const Duration(milliseconds: 750), _flush);
  }

  void _syncWatch() {
    final source = _source;
    final workspace = _workspace;
    if (!_active ||
        source == null ||
        workspace == null ||
        _watchId != null ||
        _attempts >= 4) {
      return;
    }
    try {
      if (!source.supportsWorkspaceWatch) return;
    } on NoSuchMethodError {
      return;
    } on UnsupportedError {
      return;
    }
    _retry?.cancel();
    _retry = null;
    _attempts++;
    final id = const Uuid().v4();
    final generation = ++_watchGeneration;
    _watchId = id;
    unawaited(_startWatch(source, workspace, id, generation));
  }

  Future<void> _startWatch(
    MobileRuntimeClient source,
    String workspace,
    String id,
    int generation,
  ) async {
    bool current() =>
        generation == _watchGeneration &&
        _watchId == id &&
        identical(source, _source) &&
        _active;
    try {
      await source.startWorkspaceFileWatch(workspace, id);
      if (current()) {
        // Reconcile the gap between the initial read and native attachment.
        _queueRefresh();
      } else {
        await _stop(source, id);
      }
    } on Object {
      // The ID is chosen before admission, so stop can cancel even a
      // timed-out or not-yet-completed Host start.
      unawaited(_stop(source, id));
      if (current()) {
        _watchId = null;
        _scheduleRetry();
      }
    }
  }

  void _scheduleRetry() {
    if (!_active || _attempts >= 4) return;
    _retry?.cancel();
    _retry = Timer(
      Duration(milliseconds: 300 * (1 << _attempts.clamp(0, 3))),
      () {
        _retry = null;
        _syncWatch();
      },
    );
  }

  Future<void> _stop(MobileRuntimeClient source, String id) async {
    try {
      await source.stopWorkspaceFileWatch(id);
    } on Object {
      // Transport loss is also cleaned up by the Host connection owner.
    }
  }

  void _releaseWatch() {
    _watchGeneration++;
    _retry?.cancel();
    _retry = null;
    final id = _watchId;
    final source = _source;
    _watchId = null;
    if (id != null && source != null) unawaited(_stop(source, id));
  }

  void _flush() {
    _quiet?.cancel();
    _quiet = null;
    _deadline?.cancel();
    _deadline = null;
    onChanged();
  }

  void _retire() {
    _releaseWatch();
    _generation++;
    _quiet?.cancel();
    _quiet = null;
    _deadline?.cancel();
    _deadline = null;
    final subscription = _subscription;
    _subscription = null;
    if (subscription != null) unawaited(subscription.cancel());
  }

  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _visible = false;
    _retire();
    _source = null;
    _workspace = null;
  }
}
