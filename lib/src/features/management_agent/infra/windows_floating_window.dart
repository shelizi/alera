// coverage:ignore-file
// Thin adapter over the native windows; what they do is decided and tested in
// ManagementFloatingPanel and ManagementAnywhereShortcut.
import 'dart:async';

import 'package:alera/src/features/management_agent/application/management_anywhere_shortcut.dart';
import 'package:alera/src/features/management_agent/application/management_floating_panel.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:multiview_desktop/multiview_desktop.dart';

/// Files dropped on a window other than the main one, [point] in its device
/// pixels. The drop plugin only knows the main window.
typedef ManagementWindowDrop = ({int viewId, Offset point, List<String> paths});

/// Completes after the next frame, also while every window of Alera is hidden
/// and Flutter draws nothing on its own.
Future<void> managementDrawn() {
  final binding = SchedulerBinding.instance;
  final drawn = binding.endOfFrame;
  if (!binding.framesEnabled) binding.scheduleForcedFrame();
  return drawn;
}

final class WindowsFloatingWindow
    implements ManagementFloatingWindowHost, SystemShortcutPort {
  WindowsFloatingWindow({required this.available}) {
    if (available) _channel.setMethodCallHandler(_handle);
  }

  static const _channel = MethodChannel('dev.leynier.alera/floating_window');

  @override
  final bool available;

  final _drops = StreamController<ManagementWindowDrop>.broadcast();
  final _pressed = StreamController<bool>.broadcast();

  /// The id that the engine gives a window, by the id of the package.
  final _views = <int, int>{};

  Stream<ManagementWindowDrop> get drops => _drops.stream;

  /// Whether a window of Alera was in front.
  Stream<bool> get shortcutPressed => _pressed.stream;

  Future<void> _handle(MethodCall call) async {
    switch (call.method) {
      case 'shortcutPressed':
        _pressed.add(call.arguments == true);
      case 'filesDropped':
        final values = call.arguments as Map;
        _drops.add((
          viewId: values['viewId'] as int,
          point: Offset(
            (values['x'] as int).toDouble(),
            (values['y'] as int).toDouble(),
          ),
          paths: (values['paths'] as List).cast<String>(),
        ));
      default:
        throw MissingPluginException(call.method);
    }
  }

  @override
  Listenable get changes =>
      available ? MultiViewDesktop.allWindowIdsNotifier : const _Never();

  @override
  bool isOpen(int window) => MultiViewDesktop.allWindowViewIds.contains(window);

  @override
  Future<int> open(
    WidgetBuilder content, {
    required Rect place,
    required bool keepOnTop,
  }) async {
    final built = Completer<int>();
    final shown = openWindow(
      (context, window) {
        _views[window] = View.of(context).viewId;
        if (!built.isCompleted) built.complete(window);
        return Builder(builder: content);
      },
      options: const WindowOptions(
        title: 'Alera',
        size: Size(420, 720),
        minimumSize: Size(340, 360),
        // Null keeps the place that is set below.
        alignment: null,
        showOnInit: false,
      ),
    );
    unawaited(
      shown.then<void>(
        (_) {},
        onError: (Object error, StackTrace stack) {
          if (!built.isCompleted) built.completeError(error, stack);
        },
      ),
    );
    final frames = Timer.periodic(const Duration(milliseconds: 30), (_) {
      final binding = SchedulerBinding.instance;
      if (!binding.framesEnabled) binding.scheduleForcedFrame();
    });
    try {
      final window = await built.future.timeout(const Duration(seconds: 15));
      final desktop = MultiViewDesktop.fromId(window);
      try {
        // The second time in the scale of the screen it is on now.
        desktop
          ..setPhysicalBounds(place)
          ..setPhysicalBounds(place);
        await setKeepOnTop(window, keepOnTop);
        await _channel.invokeMethod<void>('acceptFiles', {
          'viewId': _views[window],
        });
      } finally {
        // Without it the package waits for the window forever.
        desktop.completeShow();
      }
      await shown.timeout(const Duration(seconds: 15));
      return window;
    } finally {
      frames.cancel();
    }
  }

  @override
  Future<void> close(int window) async {
    await MultiViewDesktop.fromId(window).closeWindow();
    _views.remove(window);
  }

  @override
  void focus(int window) => MultiViewDesktop.fromId(window).focus();

  @override
  bool hasKeyboard(int window) => MultiViewDesktop.fromId(window).isFocused();

  @override
  Future<void> setKeepOnTop(int window, bool value) =>
      _channel.invokeMethod<void>('setKeepOnTop', {
        'viewId': _views[window],
        'value': value,
      });

  @override
  Future<void> returnKeyboard(int window) =>
      _channel.invokeMethod<void>('returnKeyboard', {'viewId': _views[window]});

  @override
  Rect? place(int window) {
    if (!isOpen(window)) return null;
    final desktop = MultiViewDesktop.fromId(window);
    return desktop.isMinimized() || desktop.isMaximized()
        ? null
        : desktop.getPhysicalBounds();
  }

  @override
  Rect? get mainPlace => MultiViewDesktop.main.getPhysicalBounds();

  @override
  List<ManagementScreen> get screens => [
    for (final display in MultiViewDesktopScreen.instance.all())
      if (display.physicalWorkArea ?? display.physicalBounds case final area?)
        (area: area, scale: (display.scaleFactor ?? 1).toDouble()),
  ];

  @override
  Future<bool> register(SystemShortcut shortcut) async =>
      await _channel.invokeMethod<bool>('registerShortcut', {
        'modifiers': shortcut.modifiers,
        'key': shortcut.key,
      }) ??
      false;

  @override
  Future<void> release() => _channel.invokeMethod<void>('releaseShortcut');

  void dispose() {
    if (available) _channel.setMethodCallHandler(null);
    unawaited(_drops.close());
    unawaited(_pressed.close());
  }
}

final class _Never implements Listenable {
  const _Never();
  @override
  void addListener(VoidCallback listener) {}
  @override
  void removeListener(VoidCallback listener) {}
}
