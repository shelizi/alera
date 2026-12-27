import 'package:alera/src/features/management_agent/application/management_anywhere_shortcut.dart';
import 'package:alera/src/features/management_agent/application/management_floating_choice_store.dart';
import 'package:alera/src/features/management_agent/application/management_floating_panel.dart';
import 'package:flutter/widgets.dart';

/// A window that exists only in the test.
final class FakeFloatingWindow extends ChangeNotifier
    implements ManagementFloatingWindowHost {
  FakeFloatingWindow({this.available = true});

  @override
  final bool available;
  final log = <String>[];
  WidgetBuilder? content;
  int? window;
  int _next = 2;
  bool focused = false;
  bool fails = false;
  bool onTop = false;
  Rect? at;

  @override
  Rect? mainPlace = const Rect.fromLTWH(100, 100, 800, 600);
  @override
  List<ManagementScreen> screens = [
    (area: const Rect.fromLTWH(0, 0, 1920, 1040), scale: 1),
  ];

  @override
  Listenable get changes => this;
  @override
  bool isOpen(int window) => window == this.window;

  @override
  Future<int> open(
    WidgetBuilder content, {
    required Rect place,
    required bool keepOnTop,
  }) async {
    log.add('open');
    if (fails) throw StateError('no window');
    this.content = content;
    at = place;
    onTop = keepOnTop;
    focused = true;
    window = _next++;
    notifyListeners();
    return window!;
  }

  /// Also what the button in the title bar does.
  void closedByPerson() {
    window = null;
    content = null;
    focused = false;
    notifyListeners();
  }

  @override
  Future<void> close(int window) async {
    log.add('close');
    closedByPerson();
  }

  @override
  void focus(int window) {
    log.add('focus');
    focused = true;
  }

  @override
  bool hasKeyboard(int window) => focused;
  @override
  Future<void> setKeepOnTop(int window, bool value) async => onTop = value;
  @override
  Future<void> returnKeyboard(int window) async => log.add('return');
  @override
  Rect? place(int window) => at;
}

final class FakeFloatingChoice implements ManagementFloatingChoiceRepository {
  ManagementFloatingChoice choice = managementFloatingDefaults;
  @override
  Future<ManagementFloatingChoice> load() async => choice;
  @override
  Future<void> save(ManagementFloatingChoice choice) async =>
      this.choice = choice;
}

/// Never reaches Windows: a real shortcut would be taken from the person at
/// the computer.
final class FakeSystemShortcuts implements SystemShortcutPort {
  bool taken = false;
  final log = <String>[];
  @override
  Future<bool> register(SystemShortcut shortcut) async {
    log.add('${shortcut.modifiers}+${shortcut.key}${taken ? ' taken' : ''}');
    return !taken;
  }

  @override
  Future<void> release() async => log.add('release');
}
