import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_management_ui/management_bots.dart';
import 'package:alera_mobile/management_client.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/management/application/management_access.dart';
import 'package:alera_web/src/features/management/application/open_chats.dart';
import 'package:alera_web/src/features/management/presentation/bot_commands.dart';
import 'package:alera_web/src/features/management/presentation/group_chat_page.dart';
import 'package:alera_web/src/features/management/presentation/management_files.dart';
import 'package:alera_web/src/features/management/presentation/management_unavailable.dart';
import 'package:alera_web/src/features/workbench/application/terminal_transfer.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The open chats above the workspace. They belong to no project, so they are
/// listed apart from its tabs. Empty while nothing is open.
class const ChatTabStrip({super.key, required final String runtimeId})
    extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final tabs = ref.watch(openChatsProvider(runtimeId));
    if (tabs.ids.isEmpty) return const SizedBox.shrink();
    final view = ref.watch(currentWorkbenchViewProvider);
    final chats = ref.read(openChatsProvider(runtimeId).notifier);
    Widget strip(ManagementBotsController? bots) => Container(
      width: double.infinity,
      decoration: const BoxDecoration(
        color: AleraTokens.surface,
        border: Border(bottom: BorderSide(color: AleraTokens.borderSubtle)),
      ),
      child: SingleChildScrollView(
        scrollDirection: .horizontal,
        padding: const EdgeInsets.symmetric(
          horizontal: AleraTokens.space8,
          vertical: AleraTokens.space4,
        ),
        child: Row(
          spacing: AleraTokens.space4,
          children: [
            _ChatTab(
              label: context.tr('Workspace'),
              icon: LucideIcons.squareTerminal,
              selected: view == .workspace,
              onTap: () => ref
                  .read(currentWorkbenchViewProvider.notifier)
                  .show(.workspace),
            ),
            for (final id in tabs.ids)
              _ChatTab(
                key: ValueKey('chat-tab-$id'),
                label: id == OpenChats.roomId
                    ? context.tr('Group Chat')
                    : _label(context, bots, id),
                icon: id == OpenChats.roomId
                    ? LucideIcons.messagesSquare
                    : LucideIcons.bot,
                selected: view == .chats && id == tabs.active,
                onTap: () => chats.open(id),
                onClose: () => chats.close(id),
              ),
          ],
        ),
      ),
    );
    if (tabs.ids.every((id) => id == OpenChats.roomId)) return strip(null);
    final bots = ref.watch(managementBotsProvider(runtimeId));
    return ListenableBuilder(listenable: bots, builder: (_, _) => strip(bots));
  }

  String _label(
    BuildContext context,
    ManagementBotsController? bots,
    String chat,
  ) {
    final bot = bots?.botOf(chat);
    return bot == null
        ? context.tr('Bot Chat')
        : mobileBotChatLabel(context, bot, bots!.chats[chat]);
  }
}

class const _ChatTab({
  super.key,
  required final String label,
  required final IconData icon,
  required final bool selected,
  required final VoidCallback onTap,
  final VoidCallback? onClose,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final color = selected
        ? AleraTokens.foreground
        : AleraTokens.foregroundMuted;
    final shape = BorderRadius.circular(AleraTokens.radiusSm);
    return Listener(
      // Like the tabs of a workspace, a middle click closes.
      onPointerDown: (event) {
        if (event.buttons == kMiddleMouseButton) onClose?.call();
      },
      child: Material(
        color: selected ? AleraTokens.surfaceElevated : Colors.transparent,
        borderRadius: shape,
        child: InkWell(
          onTap: onTap,
          borderRadius: shape,
          child: Padding(
            padding: const EdgeInsets.symmetric(
              horizontal: AleraTokens.space8,
              vertical: AleraTokens.space4,
            ),
            child: Row(
              spacing: AleraTokens.space6,
              children: [
                Icon(icon, size: AleraWebTokens.iconMd, color: color),
                ConstrainedBox(
                  constraints: const BoxConstraints(
                    maxWidth: AleraTokens.tabTitleMaxWidthEditor,
                  ),
                  child: Tooltip(
                    message: label,
                    child: Text(
                      label,
                      maxLines: 1,
                      overflow: .ellipsis,
                      style: Theme.of(context).textTheme.bodySmall
                          ?.copyWith(color: color),
                    ),
                  ),
                ),
                if (onClose != null)
                  IconAction(
                    tooltip: 'Close Tab',
                    icon: LucideIcons.x,
                    size: AleraTokens.space20,
                    iconSize: AleraTokens.iconSm,
                    onPressed: onClose,
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// The chat on screen, over the workspace.
class const OpenChatPage({
  super.key,
  required final String runtimeId,
  required final void Function(String workspaceId, {String? tabId})
  onOpenTerminal,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final tabs = ref.watch(openChatsProvider(runtimeId));
    final chats = ref.read(openChatsProvider(runtimeId).notifier);
    final id = tabs.active;
    if (id == null) return const SizedBox.shrink();
    if (id == OpenChats.roomId) {
      return GroupChatPage(
        key: ValueKey(runtimeId),
        runtimeId: runtimeId,
        onOpenTerminal: onOpenTerminal,
        // A chat with a tab of its own is written to there.
        elsewhere: {...tabs.ids}..remove(id),
        onShowElsewhere: chats.open,
        onClose: () => chats.close(id),
      );
    }
    final provider = managementAccessProvider(runtimeId);
    final scope = ref.watch(provider);
    final management = ref.read(provider.notifier);
    final bots = ref.watch(managementBotsProvider(runtimeId));
    final access = scope.access;
    if (access == null) {
      return ManagementUnavailable(
        message: scope.message,
        onRefresh: management.check,
      );
    }
    final canControl = scope.connected && access['canControl'] == true;
    final commands = BotCommands(
      context: context,
      ref: ref,
      runtimeId: runtimeId,
      controller: bots,
      canControl: canControl,
    );
    return ListenableBuilder(
      listenable: bots,
      builder: (context, _) {
        final bot = bots.botOf(id);
        return ManagementAgentPanel(
          key: ValueKey(id),
          client: management.client,
          memory: ref.watch(managementDraftsProvider(runtimeId)).bots,
          mobileAccess: access,
          connected: scope.connected,
          onlySessionId: id,
          onClose: () => chats.close(id),
          platform: ManagementChatPlatform(
            pickFiles: () =>
                pickManagementFiles(ref.read(terminalTransferProvider)),
            openChat: (chat, _) => commands.openFork(chat).ignore(),
            removeChat: canControl && bot != null
                ? () => commands.removeChat(bot, id).ignore()
                : null,
            agentIcon: managementAgentIcon,
            identity: bot == null
                ? null
                : ManagementChatIdentity(
                    name: bot.name,
                    purpose: bot.purpose,
                    home: bot.homeSessionId == id,
                    picture: (size) => Icon(
                      managementBotIcons[bot.avatar] ??
                          managementBotIcons['bot'],
                      size: size * 0.7,
                    ),
                  ),
          ),
        );
      },
    );
  }
}
