import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/management/application/open_chats.dart';
import 'package:alera_web/src/features/management/application/room_status.dart';
import 'package:alera_web/src/features/workbench/application/agent_activity.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_command.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_layout.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Pages and tools of the whole workbench, at the far left as on the desktop.
class const WorkbenchRail({
  super.key,
  required final String runtimeId,
  required final bool sidebarOpen,
  required final VoidCallback onToggleSidebar,
  required final VoidCallback onQuickOpen,
  required final VoidCallback onCommandPalette,
  required final VoidCallback onSettings,

  /// Shown in the middle while the sidebar is collapsed.
  final Widget? projects,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final view = ref.watch(currentWorkbenchViewProvider);
    final attention = ref.watch(agentAttentionCountProvider(runtimeId));
    Widget button(
      String tooltip,
      IconData icon,
      VoidCallback onPressed, {
      bool selected = false,
    }) => Padding(
      padding: const EdgeInsets.symmetric(vertical: AleraTokens.space6),
      child: IconAction(
        tooltip: tooltip,
        icon: icon,
        selected: selected,
        onPressed: onPressed,
      ),
    );
    Widget page(String tooltip, IconData icon, WorkbenchView target) => button(
      tooltip,
      icon,
      () => ref.read(currentWorkbenchViewProvider.notifier).show(target),
      selected: view == target,
    );
    Widget counted(int count, Widget child) => Badge.count(
      count: count,
      isLabelVisible: count > 0,
      backgroundColor: AleraTokens.warning,
      textColor: AleraTokens.bg,
      child: child,
    );
    return Container(
      width: AleraWebTokens.railWidth,
      decoration: const BoxDecoration(
        color: AleraTokens.surface,
        border: Border(right: BorderSide(color: AleraTokens.borderSubtle)),
      ),
      child: Column(
        children: [
          SizedBox(
            height: AleraWebTokens.headerHeight,
            child: Center(
              child: IconAction(
                tooltip: sidebarOpen ? 'Collapse Sidebar' : 'Expand Sidebar',
                icon: LucideIcons.panelLeft,
                onPressed: onToggleSidebar,
              ),
            ),
          ),
          const Divider(height: 1, color: AleraTokens.borderSubtle),
          // A short window scrolls the pages instead of cutting them off.
          Expanded(
            child: SingleChildScrollView(
              child: Column(
                children: [
                  const SizedBox(height: AleraTokens.space4),
                  page('Workspace', LucideIcons.layers, .workspace),
                  counted(
                    ref.watch(roomBadgeProvider(runtimeId)),
                    button(
                      'Group Chat',
                      LucideIcons.messagesSquare,
                      ref
                          .read(openChatsProvider(runtimeId).notifier)
                          .toggleRoom,
                      selected:
                          ref.watch(shownChatProvider(runtimeId)) ==
                          OpenChats.roomId,
                    ),
                  ),
                  counted(
                    attention,
                    page('Global Agents', LucideIcons.bell, .agents),
                  ),
                  page('Automations', LucideIcons.calendarClock, .automations),
                  if (projects case final projects?) ...[
                    const SizedBox(height: AleraTokens.space4),
                    const Divider(height: 1, color: AleraTokens.borderSubtle),
                    projects,
                  ],
                ],
              ),
            ),
          ),
          button(
            '${context.tr('Quick Open')} '
            '(${WorkbenchCommand.quickOpen.shortcut(defaultTargetPlatform)})',
            LucideIcons.fileSearch,
            onQuickOpen,
          ),
          button('Command Palette', LucideIcons.keyboard, onCommandPalette),
          button('Settings', LucideIcons.settings, onSettings),
          const SizedBox(height: AleraTokens.space4),
        ],
      ),
    );
  }
}
