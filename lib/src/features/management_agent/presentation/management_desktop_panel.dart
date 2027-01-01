import 'dart:async';

import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera/src/features/management_agent/application/management_bot_tabs.dart';
import 'package:alera/src/features/management_agent/application/management_bot_tabs_store.dart';
import 'package:alera/src/features/management_agent/presentation/management_chat_platform.dart';
import 'package:alera/src/features/management_agent/presentation/management_desktop_web_links.dart';
import 'package:alera/src/features/workbench/application/workbench_controller.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera/src/features/workbench/presentation/workbench_dialog_launchers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// The management agent beside the work area, at the lower right of the main
/// window or in a window of its own.
class ManagementDesktopPanel extends ConsumerWidget {
  const ManagementDesktopPanel({
    super.key,
    required this.onClose,
    required this.onContinueInWorkArea,
    required this.onShowChat,
    required this.onShowRoom,
    required this.composerBuilder,
    required this.takesKeyboard,
    this.onOpenWorker,
    this.expanded = false,
    this.onToggleSize,
    this.navigationTarget,
    this.window,
  });

  final VoidCallback onClose;

  /// Told before the work area shows what this panel showed.
  final VoidCallback onContinueInWorkArea;

  /// Told once the work area shows a Terminal.
  final VoidCallback? onOpenWorker;
  final ValueChanged<String> onShowChat;
  final VoidCallback onShowRoom;
  final ManagementComposerBuilder composerBuilder;
  final bool takesKeyboard;
  final bool expanded;
  final VoidCallback? onToggleSize;
  final ({Object request, String id})? navigationTarget;
  final ManagementPanelWindow? window;

  void _showInWorkArea(WidgetRef ref, String id) {
    onContinueInWorkArea();
    if (ref.read(managementBotTabsProvider).contains(id)) {
      onShowChat(id);
    } else {
      // The page of the group chat shows it already.
      onShowRoom();
    }
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final host = ref.watch(runtimeHostClientProvider);
    final tabs = ref.watch(managementBotTabsProvider);
    final chats = ref.read(managementBotTabsProvider.notifier);
    final memory = chats.memory;
    final client = ManagementAgentClient(host.runtimeRequest);
    // The label above the composer follows the tab in front.
    ref.watch(
      workbenchControllerProvider.select(
        (state) => (state.activeWorkspaceId, state.activeWorkspaceTab?.id),
      ),
    );
    return ManagementDesktopWebLinks(
      child: ManagementAgentPanel(
        key: ObjectKey(host),
        client: client,
        memory: memory,
        onClose: onClose,
        expanded: expanded,
        takesKeyboard: takesKeyboard,
        onToggleSize: onToggleSize,
        navigationTarget: navigationTarget,
        window: window,
        sessionsElsewhere: tabs.shown,
        onShowElsewhere: (id) => _showInWorkArea(ref, id),
        roomElsewhere: tabs.shown.contains(ManagementBotTab.roomId),
        onChosen: chats.chooseInDock,
        composerBuilder: composerBuilder,
        platform: managementDesktopChatPlatform(
          ref,
          client,
          besideEditor: true,
          openRoom: () {
            chats.showRoom(memory.selectedRoom ?? '');
            onContinueInWorkArea();
            onShowRoom();
          },
          onWorkerShown: onOpenWorker,
          // A window of its own is too small for the settings.
          pairComputers: window?.floating == true
              ? null
              : () => unawaited(
                  openSettingsDialog(context, initialSectionId: 'peerAccess'),
                ),
        ),
      ),
    );
  }
}
