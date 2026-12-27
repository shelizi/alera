import 'dart:async';

import 'package:alera/src/app/providers.dart';
import 'package:alera/src/features/keyboard/application/keybinding_resolver.dart';
import 'package:alera/src/features/keyboard/domain/key_chord.dart';
import 'package:alera/src/features/management_agent/application/management_anywhere_shortcut.dart';
import 'package:alera/src/features/management_agent/presentation/management_floating_providers.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Keeps the shortcut that works in any program as the settings have it, for
/// as long as the main window exists.
class ManagementAnywhereShortcutScope extends ConsumerStatefulWidget {
  const ManagementAnywhereShortcutScope({super.key, required this.child});
  final Widget child;

  @override
  ConsumerState<ManagementAnywhereShortcutScope> createState() =>
      _ManagementAnywhereShortcutScopeState();
}

class _ManagementAnywhereShortcutScopeState
    extends ConsumerState<ManagementAnywhereShortcutScope> {
  ManagementAnywhereShortcut? _shortcut;
  AppLifecycleListener? _front;

  KeyChord? get _chord => KeybindingResolver(
    settings: ref.read(settingsControllerProvider).keyboard,
  ).effectiveChords(.toggleManagementAgentAnywhere).firstOrNull;

  @override
  void initState() {
    super.initState();
    if (!ref.read(managementFloatingWindowHostProvider).available) return;
    final shortcut = ref.read(managementAnywhereShortcutProvider);
    _shortcut = shortcut;
    unawaited(shortcut.use(_chord));
    ref.listenManual(
      settingsControllerProvider.select((settings) => settings.keyboard),
      (_, _) => unawaited(shortcut.use(_chord)),
    );
    _front = AppLifecycleListener(
      onResume: () => unawaited(shortcut.cameToFront()),
    );
  }

  @override
  void dispose() {
    _front?.dispose();
    if (_shortcut case final shortcut?) unawaited(shortcut.stop());
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
