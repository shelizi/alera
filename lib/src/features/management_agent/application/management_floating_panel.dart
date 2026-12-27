import 'dart:async';
import 'dart:math' as math;

import 'package:alera/src/features/app_window/domain/app_window_state.dart';
import 'package:alera/src/features/management_agent/application/management_floating_choice_store.dart';
import 'package:flutter/widgets.dart';
import 'package:logging/logging.dart';

/// The usable part of a screen in device pixels.
typedef ManagementScreen = ({Rect area, double scale});

/// The second native window. Places are in device pixels.
abstract interface class ManagementFloatingWindowHost {
  /// Whether this start of Alera can show more than one window.
  bool get available;

  /// Told when a window was opened or closed, by whomever.
  Listenable get changes;
  bool isOpen(int window);

  /// Completes when the window is shown and has the keyboard.
  Future<int> open(
    WidgetBuilder content, {
    required Rect place,
    required bool keepOnTop,
  });
  Future<void> close(int window);

  /// Brings the window to the front with the keyboard.
  void focus(int window);
  bool hasKeyboard(int window);

  /// Never takes the keyboard.
  Future<void> setKeepOnTop(int window, bool value);

  /// Activates the window that was used before [window].
  Future<void> returnKeyboard(int window);

  /// Null while the window is minimized or fills the screen.
  Rect? place(int window);
  Rect? get mainPlace;
  List<ManagementScreen> get screens;
}

/// The same panel inside the main window.
abstract interface class ManagementDockPort {
  bool get isOpen;
  void open({bool typing = false});
  void hide();
}

/// Where the floating window opens: at its last place, moved back into view
/// when that is on no screen, or first at the right edge of the screen that
/// Alera is on.
Rect managementFloatingPlace({
  required Rect? last,
  required Rect? main,
  required List<ManagementScreen> screens,
}) {
  final areas = [for (final screen in screens) screen.area];
  if (last != null) {
    return clampWindowBoundsToVisibleDisplays(last, areas) ?? last;
  }
  if (screens.isEmpty) return const Rect.fromLTWH(80, 80, 420, 720);
  double shared(ManagementScreen screen) {
    final both = main?.intersect(screen.area);
    return both == null || both.isEmpty ? 0 : both.width * both.height;
  }

  final screen = screens.reduce((a, b) => shared(b) > shared(a) ? b : a);
  final area = screen.area;
  final width = math.min(420 * screen.scale, area.width);
  final height = math.min(720 * screen.scale, area.height);
  return Rect.fromLTWH(
    area.right - width,
    area.top + (area.height - height) / 2,
    width,
    height,
  );
}

/// Decides whether the management agent is in the main window or in a window
/// of its own. It is never in both, so a conversation has one composer.
class ManagementFloatingPanel extends ChangeNotifier {
  ManagementFloatingPanel({
    required this.host,
    required this.store,
    required this.dock,
    required this.content,
    required this.drawn,
    required this.showMainWindow,
    this.watchPlaceEvery = const Duration(milliseconds: 250),
  }) {
    host.changes.addListener(_windowsChanged);
    _loaded = _load();
  }

  final ManagementFloatingWindowHost host;
  final ManagementFloatingChoiceRepository store;
  final ManagementDockPort dock;
  final WidgetBuilder content;

  /// Completes once what was changed is drawn, so that one panel has kept its
  /// draft before the other one reads it.
  final Future<void> Function() drawn;
  final Future<void> Function() showMainWindow;

  /// Closing a window from its title bar is not announced in time to read its
  /// place then.
  final Duration watchPlaceEvery;

  late final Future<void> _loaded;
  ManagementFloatingChoice _choice = managementFloatingDefaults;
  Future<void> _steps = Future.value();
  Future<void> _saving = Future.value();
  Timer? _watch;
  bool _placeUnsaved = false;
  int? _window;
  bool _showsContent = false;
  bool _disposed = false;
  ({Object request, String id})? _target;

  bool get available => host.available;
  bool get isOpen => _window != null;
  bool get keepsOnTop => _choice.keepOnTop;

  /// False for the moment before the window closes, so that the panel is gone
  /// before the main window shows it.
  bool get showsContent => _showsContent;

  /// A conversation that was asked for while the window is open.
  ({Object request, String id})? get target => _target;

  /// The shortcut that Windows reports instead of giving it to a window.
  Future<void> shortcutPressed({required bool inAlera}) =>
      inAlera ? toggle() : toggleAnywhere();

  /// The shortcut in a window of Alera: where the panel was last.
  Future<void> toggle() {
    if (!available) {
      _toggleDock();
      return Future.value();
    }
    return _step(() async {
      if (isOpen) return _raiseOrClose();
      if (_choice.floats && !dock.isOpen) return _open();
      _toggleDock();
    });
  }

  /// The shortcut in another program: always the floating window.
  Future<void> toggleAnywhere() => !available
      ? Future.value()
      : _step(() => isOpen ? _raiseOrClose() : _open());

  /// The button in the main window. [sessionId] is what it leads to.
  Future<void> press({String? sessionId}) => _step(() async {
    if (isOpen) {
      if (sessionId != null) _target = (request: Object(), id: sessionId);
      host.focus(_window!);
      _changed();
    } else if (_choice.floats && !dock.isOpen) {
      await _open();
    } else {
      dock.isOpen ? dock.hide() : dock.open();
    }
  });

  Future<void> popOut() => _step(_open);

  Future<void> moveToDock() => _step(() async {
    if (!isOpen) return;
    await _close();
    _remember(floats: false);
    await showMainWindow();
    dock.open(typing: true);
  });

  Future<void> close() => _step(() async {
    if (isOpen) await _close(returnKeyboard: true);
  });

  /// Closes it because the main window shows its conversation now.
  Future<void> continueInMainWindow() => _step(() async {
    if (isOpen) await _close();
    await showMainWindow();
  });

  Future<void> setKeepOnTop(bool value) => _step(() async {
    _remember(keepOnTop: value);
    _changed();
    if (_window case final window?) await host.setKeepOnTop(window, value);
  });

  void _toggleDock() => dock.isOpen ? dock.hide() : dock.open(typing: true);

  Future<void> _raiseOrClose() async {
    final window = _window!;
    if (host.hasKeyboard(window)) return _close(returnKeyboard: true);
    host.focus(window);
  }

  Future<void> _open() async {
    if (isOpen || !available) return;
    final docked = dock.isOpen;
    if (docked) {
      dock.hide();
      await drawn();
    }
    _showsContent = true;
    try {
      final window = await host.open(
        content,
        place: managementFloatingPlace(
          last: _choice.place,
          main: host.mainPlace,
          screens: host.screens,
        ),
        keepOnTop: _choice.keepOnTop,
      );
      if (_disposed) {
        await host.close(window);
        return;
      }
      if (!host.isOpen(window)) return;
      _window = window;
    } catch (error, stack) {
      _showsContent = false;
      _log.warning('The floating window was not opened', error, stack);
      if (docked) dock.open(typing: true);
      return;
    }
    _remember(floats: true);
    _watch = Timer.periodic(watchPlaceEvery, (_) => _watchPlace());
    _changed();
  }

  Future<void> _close({bool returnKeyboard = false}) async {
    final window = _window!;
    _readPlace();
    if (returnKeyboard && host.hasKeyboard(window)) {
      await host.returnKeyboard(window);
    }
    _showsContent = false;
    _changed();
    await drawn();
    try {
      await host.close(window);
    } finally {
      _gone();
    }
  }

  void _windowsChanged() {
    if (_window case final window? when !host.isOpen(window)) _gone();
  }

  void _gone() {
    if (_window == null) return;
    _window = null;
    _showsContent = false;
    _target = null;
    _watch?.cancel();
    if (_placeUnsaved) _save();
    _changed();
  }

  bool _readPlace() {
    final place = _window == null ? null : host.place(_window!);
    if (place == null || place == _choice.place) return false;
    _choice = (
      floats: _choice.floats,
      keepOnTop: _choice.keepOnTop,
      place: place,
    );
    return _placeUnsaved = true;
  }

  /// Written once the window rests.
  void _watchPlace() {
    if (!_readPlace() && _placeUnsaved) _save();
  }

  void _remember({bool? floats, bool? keepOnTop}) {
    _choice = (
      floats: floats ?? _choice.floats,
      keepOnTop: keepOnTop ?? _choice.keepOnTop,
      place: _choice.place,
    );
    _save();
  }

  void _save() {
    _placeUnsaved = false;
    final choice = _choice;
    _saving = _saving.then((_) async {
      try {
        await store.save(choice);
      } catch (error) {
        _log.warning('The window was not remembered: ${error.runtimeType}');
      }
    });
  }

  Future<void> _load() async {
    try {
      _choice = await store.load();
    } catch (error) {
      _log.warning('The window was not restored: ${error.runtimeType}');
    }
  }

  /// One after the other, so that two quick presses open and close it.
  Future<void> _step(Future<void> Function() action) =>
      _steps = _steps.then((_) async {
        await _loaded;
        if (_disposed) return;
        try {
          await action();
        } catch (error, stack) {
          _log.warning('The floating window failed', error, stack);
        }
      });

  void _changed() {
    if (!_disposed) notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    _watch?.cancel();
    host.changes.removeListener(_windowsChanged);
    super.dispose();
  }

  static final _log = Logger('AleraFloatingPanel');
}
