import 'dart:async';

import 'package:alera/src/features/agent_status/application/agent_status_providers.dart';
import 'package:alera/src/features/management_agent/application/management_anywhere_shortcut.dart';
import 'package:alera/src/features/management_agent/application/management_dock_visibility.dart';
import 'package:alera/src/features/management_agent/application/management_floating_choice_store.dart';
import 'package:alera/src/features/management_agent/application/management_floating_panel.dart';
import 'package:alera/src/features/management_agent/infra/windows_floating_window.dart';
import 'package:alera/src/features/management_agent/presentation/management_floating_window.dart';
import 'package:alera/src/features/workbench/application/detached_tab_window_service.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'management_floating_providers.g.dart';

/// Only where one engine draws all windows, which is on Windows.
@Riverpod(keepAlive: true)
WindowsFloatingWindow managementFloatingWindow(Ref ref) {
  final window = WindowsFloatingWindow(
    available: detachedTabWindows.hasExperimentalSharedBackend,
  );
  ref.onDispose(window.dispose);
  return window;
}

@Riverpod(keepAlive: true)
ManagementFloatingWindowHost managementFloatingWindowHost(Ref ref) =>
    ref.watch(managementFloatingWindowProvider);

@Riverpod(keepAlive: true)
ManagementFloatingChoiceRepository managementFloatingChoiceRepository(
  Ref ref,
) => ManagementFloatingChoiceStore.localHost();

@Riverpod(keepAlive: true)
ManagementFloatingPanel managementFloatingPanel(Ref ref) {
  final panel = ManagementFloatingPanel(
    host: ref.watch(managementFloatingWindowHostProvider),
    store: ref.watch(managementFloatingChoiceRepositoryProvider),
    dock: ref.watch(managementDockVisibilityProvider.notifier),
    content: (_) => const ManagementFloatingWindow(),
    drawn: managementDrawn,
    showMainWindow: () =>
        ref.read(agentStatusNotificationWindowActivatorProvider).showAndFocus(),
  );
  ref.onDispose(panel.dispose);
  return panel;
}

@Riverpod(keepAlive: true)
ManagementAnywhereShortcut managementAnywhereShortcut(Ref ref) {
  final window = ref.watch(managementFloatingWindowProvider);
  final shortcut = ManagementAnywhereShortcut(window);
  final pressed = window.shortcutPressed.listen(
    (inAlera) => ref
        .read(managementFloatingPanelProvider)
        .shortcutPressed(inAlera: inAlera),
  );
  ref.onDispose(() {
    unawaited(pressed.cancel());
    shortcut.dispose();
  });
  return shortcut;
}

/// What the settings say beside the shortcut.
@riverpod
ManagementAnywhereState managementAnywhereState(Ref ref) {
  final shortcut = ref.watch(managementAnywhereShortcutProvider);
  shortcut.addListener(ref.invalidateSelf);
  ref.onDispose(() => shortcut.removeListener(ref.invalidateSelf));
  return shortcut.state;
}
