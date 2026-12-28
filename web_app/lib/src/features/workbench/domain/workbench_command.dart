import 'package:flutter/services.dart';

/// A key with its modifiers. [mod] is Command on macOS and Ctrl elsewhere.
class const KeyBinding(
  final LogicalKeyboardKey key, {
  final bool mod = false,
  final bool shift = false,
  final bool alt = false,
}) {
  bool matches(
    LogicalKeyboardKey pressed,
    HardwareKeyboard keyboard, {
    required TargetPlatform platform,
  }) {
    final mac = platform == TargetPlatform.macOS;
    return pressed == key &&
        mod == (mac ? keyboard.isMetaPressed : keyboard.isControlPressed) &&
        !(mac ? keyboard.isControlPressed : keyboard.isMetaPressed) &&
        shift == keyboard.isShiftPressed &&
        alt == keyboard.isAltPressed &&
        // AltGr types characters, but some systems report it as Ctrl and Alt.
        !keyboard.isLogicalKeyPressed(LogicalKeyboardKey.altGraph);
  }

  String label(TargetPlatform platform) {
    final mac = platform == TargetPlatform.macOS;
    final name = switch (key) {
      LogicalKeyboardKey.arrowLeft => 'Left',
      LogicalKeyboardKey.arrowRight => 'Right',
      LogicalKeyboardKey.comma => ',',
      LogicalKeyboardKey.bracketLeft => '[',
      LogicalKeyboardKey.bracketRight => ']',
      _ => key.keyLabel,
    };
    return [
      if (mod) mac ? '⌘' : 'Ctrl',
      if (alt) mac ? '⌥' : 'Alt',
      if (shift) mac ? '⇧' : 'Shift',
      name,
    ].join(mac ? '' : '+');
  }
}

/// Everything a shortcut or the command palette can run. The names and keys are
/// the desktop's, except where a browser keeps a key for itself: those use
/// Ctrl+Alt instead.
enum WorkbenchCommand(
  final String label, [
  final List<KeyBinding> bindings = const [],
]) {
  quickOpen('Quick Open', [KeyBinding(LogicalKeyboardKey.keyP, mod: true)]),
  commandPalette('Command Palette', [
    KeyBinding(LogicalKeyboardKey.keyP, mod: true, shift: true),
    // Firefox opens a private window with the first one.
    KeyBinding(LogicalKeyboardKey.f1),
  ]),
  toggleSidebar('Toggle Sidebar', [
    KeyBinding(LogicalKeyboardKey.keyB, mod: true),
  ]),
  togglePanel('Toggle Side Panel', [
    KeyBinding(LogicalKeyboardKey.keyB, mod: true, alt: true),
  ]),
  goBack('Go Back', [
    KeyBinding(LogicalKeyboardKey.bracketLeft, mod: true, alt: true),
  ]),
  goForward('Go Forward', [
    KeyBinding(LogicalKeyboardKey.bracketRight, mod: true, alt: true),
  ]),
  openWorkspaceView('Show Workspace'),
  openAgents('Show Global Agents'),
  searchAgentHistory('Search Agent History'),
  openGroupChat('Show Group Chat', [
    KeyBinding(LogicalKeyboardKey.keyM, mod: true, alt: true),
  ]),
  openAutomations('Show Automations'),
  openHosts('Show My Hosts'),
  openSettings('Open Settings', [
    KeyBinding(LogicalKeyboardKey.comma, mod: true),
  ]),
  addProject('Add Project', [
    KeyBinding(LogicalKeyboardKey.keyO, mod: true, shift: true),
  ]),
  newWorkspace('New Workspace', [
    KeyBinding(LogicalKeyboardKey.keyN, mod: true, alt: true),
  ]),
  showExplorer('Show Explorer'),
  findInFiles('Find in Files', [
    KeyBinding(LogicalKeyboardKey.keyF, mod: true, shift: true),
  ]),
  showSourceControl('Show Source Control'),
  showHistory('Show Commits'),
  showPullRequests('Show Pull Requests'),
  findInTerminal('Find in Terminal', [
    KeyBinding(LogicalKeyboardKey.keyF, mod: true),
  ]),
  newTerminal('New Terminal Tab', [
    KeyBinding(LogicalKeyboardKey.keyT, mod: true, alt: true),
  ]),
  closeTab('Close Tab', [
    KeyBinding(LogicalKeyboardKey.keyW, mod: true, alt: true),
  ]),
  nextTab('Next Tab', [
    KeyBinding(LogicalKeyboardKey.arrowRight, mod: true, alt: true),
  ]),
  previousTab('Previous Tab', [
    KeyBinding(LogicalKeyboardKey.arrowLeft, mod: true, alt: true),
  ]),
  goToTab1('Go to Tab 1', [KeyBinding(LogicalKeyboardKey.digit1, mod: true)]),
  goToTab2('Go to Tab 2', [KeyBinding(LogicalKeyboardKey.digit2, mod: true)]),
  goToTab3('Go to Tab 3', [KeyBinding(LogicalKeyboardKey.digit3, mod: true)]),
  goToTab4('Go to Tab 4', [KeyBinding(LogicalKeyboardKey.digit4, mod: true)]),
  goToTab5('Go to Tab 5', [KeyBinding(LogicalKeyboardKey.digit5, mod: true)]),
  goToTab6('Go to Tab 6', [KeyBinding(LogicalKeyboardKey.digit6, mod: true)]),
  goToTab7('Go to Tab 7', [KeyBinding(LogicalKeyboardKey.digit7, mod: true)]),
  goToTab8('Go to Tab 8', [KeyBinding(LogicalKeyboardKey.digit8, mod: true)]),
  goToLastTab('Go to Last Tab', [
    KeyBinding(LogicalKeyboardKey.digit9, mod: true),
  ]),
  splitRight('Split Right', [
    KeyBinding(LogicalKeyboardKey.keyD, mod: true, shift: true),
  ]),
  splitDown('Split Down', [
    KeyBinding(LogicalKeyboardKey.keyD, mod: true, alt: true),
  ]),
  closeSplit('Close Split', [
    KeyBinding(LogicalKeyboardKey.keyX, mod: true, alt: true),
  ]);

  static const tabNumbers = [
    goToTab1,
    goToTab2,
    goToTab3,
    goToTab4,
    goToTab5,
    goToTab6,
    goToTab7,
    goToTab8,
  ];

  String? shortcut(TargetPlatform platform) =>
      bindings.firstOrNull?.label(platform);

  static WorkbenchCommand? matching(
    LogicalKeyboardKey pressed,
    HardwareKeyboard keyboard,
    TargetPlatform platform,
  ) => values
      .where(
        (command) => command.bindings.any(
          (binding) => binding.matches(pressed, keyboard, platform: platform),
        ),
      )
      .firstOrNull;
}
