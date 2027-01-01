import 'dart:async';

import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera/src/design_system/icons/alera_file_icon.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera/src/features/management_agent/application/management_bot_tabs.dart';
import 'package:alera/src/features/management_agent/application/management_bot_tabs_store.dart';
import 'package:alera/src/features/management_agent/application/management_room_badge.dart';
import 'package:alera/src/features/workbench/application/global_agent_dashboard_navigation.dart';
import 'package:alera/src/features/management_agent/presentation/management_bot_avatar.dart';
import 'package:alera/src/features/management_agent/presentation/management_chat_platform.dart';
import 'package:alera/src/features/management_agent/presentation/management_composer_drop_target.dart';
import 'package:alera/src/features/management_agent/presentation/management_desktop_web_links.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:alera/src/features/workbench/application/workbench_controller.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera/src/features/workbench/presentation/workbench_dialog_launchers.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// The group chat, pinned before the tabs of the Workspace, and the files that
/// were opened from it. It belongs to no Project, so it is always there and
/// always at the same place. Chats of single Bots open in the same tab.
class ManagementBotTabStrip extends ConsumerWidget {
  const ManagementBotTabStrip({super.key, this.covered = false});

  /// Another page is on top, so nothing here is the current one.
  final bool covered;

  /// What the files may take from the tabs of the Workspace.
  static const _maxFilesWidth = 320.0;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final state = ref.watch(managementBotTabsProvider);
    final tabs = ref.read(managementBotTabsProvider.notifier);
    final count = ref.watch(managementRoomBadgeProvider);
    void show(VoidCallback open) {
      ref.read(globalAgentDashboardNavigationProvider.notifier).close();
      open();
    }

    final selected = !covered && state.showsChat;
    return Padding(
      key: const Key('management-bot-tab-strip'),
      padding: const EdgeInsets.only(left: AleraTokens.space8),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Badge.count(
            count: count,
            isLabelVisible: count > 0,
            backgroundColor: AleraTokens.warning,
            textColor: AleraTokens.bg,
            child: Semantics(
              selected: selected,
              child: Material(
                color: selected
                    ? AleraTokens.surfaceElevated
                    : Colors.transparent,
                borderRadius: BorderRadius.circular(AleraTokens.radiusSm),
                child: AleraIconButton(
                  key: const Key('management-chat-tab'),
                  tooltip: 'Group Chat',
                  icon: AleraIcons.groupChat,
                  iconColor: selected
                      ? AleraTokens.foreground
                      : AleraTokens.foregroundMuted,
                  onPressed: () => show(tabs.showChat),
                ),
              ),
            ),
          ),
          if (state.files.isNotEmpty)
            Flexible(
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: _maxFilesWidth),
                child: SingleChildScrollView(
                  scrollDirection: Axis.horizontal,
                  padding: const EdgeInsets.only(left: AleraTokens.space6),
                  child: Row(
                    children: [
                      for (final file in state.files)
                        _Tab(
                          key: ValueKey('management-file-tab-${file.id}'),
                          label: file.name,
                          icon: file.icon,
                          place: file.place,
                          selected:
                              !covered &&
                              state.showsFile &&
                              state.fileId == file.id,
                          onTap: () => show(() => tabs.showFile(file.id)),
                          onClose: () => tabs.closeFile(file.id),
                        ),
                    ],
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }
}

class _Tab extends StatelessWidget {
  const _Tab({
    super.key,
    required this.label,
    this.icon,
    this.place,
    required this.selected,
    required this.onTap,
    required this.onClose,
  });

  static const double _maxLabelWidth = 180;

  final String label;
  final IconData? icon;
  final String? place;
  final bool selected;
  final VoidCallback onTap;
  final VoidCallback onClose;

  @override
  Widget build(BuildContext context) {
    final color = selected
        ? AleraTokens.foreground
        : AleraTokens.foregroundMuted;
    return Padding(
      padding: const EdgeInsets.only(right: AleraTokens.space4),
      child: Listener(
        // Matches Workspace tabs, where a middle click closes.
        onPointerDown: (event) {
          if (event.buttons == kMiddleMouseButton) onClose();
        },
        child: Semantics(
          button: true,
          selected: selected,
          child: Material(
            color: selected ? AleraTokens.surfaceElevated : Colors.transparent,
            borderRadius: BorderRadius.circular(AleraTokens.radiusSm),
            child: InkWell(
              onTap: onTap,
              borderRadius: BorderRadius.circular(AleraTokens.radiusSm),
              child: Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: AleraTokens.space8,
                  vertical: AleraTokens.space4,
                ),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    if (icon case final icon?)
                      Icon(icon, size: 14, color: color)
                    else
                      AleraFileIcon(pathOrName: label, kind: .file, size: 14),
                    const SizedBox(width: AleraTokens.space6),
                    ConstrainedBox(
                      constraints: const BoxConstraints(
                        maxWidth: _maxLabelWidth,
                      ),
                      child: Tooltip(
                        message: [label, ?place].join('\n'),
                        child: Text(
                          label,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: Theme.of(context).textTheme.bodySmall
                              ?.copyWith(color: color),
                        ),
                      ),
                    ),
                    AleraIconButton(
                      tooltip: 'Close Tab',
                      onPressed: onClose,
                      icon: AleraIcons.close,
                      iconSize: 12,
                      minSize: 20,
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// The active chat or file, filling the main work area.
class ManagementBotChatPage extends ConsumerWidget {
  const ManagementBotChatPage({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final host = ref.watch(runtimeHostClientProvider);
    final state = ref.watch(managementBotTabsProvider);
    final tabs = ref.read(managementBotTabsProvider.notifier);
    if (state.showsFile) {
      // Every open one keeps its place and zoom.
      return IndexedStack(
        index: state.files.indexWhere((file) => file.id == state.fileId),
        sizing: StackFit.expand,
        children: [for (final file in state.files) file.view],
      );
    }
    final id = state.chat;
    if (id == ManagementBotTab.roomId) {
      final client = ManagementAgentClient(host.runtimeRequest);
      return ManagementDesktopWebLinks(
        child: ManagementAgentPanel(
          key: ValueKey((host, id, state.roomRequest)),
          client: client,
          memory: tabs.pageMemory,
          page: true,
          openPlace: _openPlace(ref),
          onClose: tabs.showWorkspace,
          onChoose: (chat, title) => _choose(tabs, chat, title),
          composerBuilder: managementComposerDropTarget,
          platform: managementDesktopChatPlatform(
            ref,
            client,
            pairComputers: () => unawaited(
              openSettingsDialog(context, initialSectionId: 'peerAccess'),
            ),
          ),
        ),
      );
    }
    return _BotChat(
      key: ValueKey((host, id)),
      client: ManagementAgentClient(host.runtimeRequest),
      id: id,
      label: state.tabs.where((tab) => tab.sessionId == id).firstOrNull?.label,
      navigationRequest: state.focusRequest,
      tabs: tabs,
    );
  }
}

/// Where this window is, or null while no worktree is open.
Widget? _openPlace(WidgetRef ref) {
  final (project, workspace) = ref.watch(
    workbenchControllerProvider.select(
      (state) => (state.activeProject, state.activeWorkspace),
    ),
  );
  return workspace == null
      ? null
      : ManagementOpenPlace(
          project: project?.name,
          worktree: workspace.name,
          branch: workspace.branch,
        );
}

/// Opens what was chosen in the list. Null is the group chat.
void _choose(ManagementBotTabs tabs, String? chat, String title) =>
    tabs.open(chat ?? ManagementBotTab.roomId, label: title);

class _BotChat extends ConsumerStatefulWidget {
  const _BotChat({
    super.key,
    required this.client,
    required this.id,
    required this.label,
    required this.navigationRequest,
    required this.tabs,
  });
  final ManagementAgentClient client;
  final String id;
  final String? label;
  final Object? navigationRequest;
  final ManagementBotTabs tabs;

  @override
  ConsumerState<_BotChat> createState() => _BotChatState();
}

class _BotChatState extends ConsumerState<_BotChat> {
  ManagementChatIdentity? _identity;

  @override
  void initState() {
    super.initState();
    unawaited(_loadIdentity());
  }

  @override
  void didUpdateWidget(covariant _BotChat oldWidget) {
    super.didUpdateWidget(oldWidget);
    // The label follows the name of the Bot.
    if (oldWidget.label != widget.label) unawaited(_loadIdentity());
  }

  Future<void> _loadIdentity() async {
    try {
      final saved = await widget.client.bots();
      final bot = saved.bots
          .where((bot) => bot.sessionIds.contains(widget.id))
          .firstOrNull;
      if (!mounted || bot == null) return;
      setState(
        () => _identity = ManagementChatIdentity(
          name: bot.name,
          purpose: bot.purpose,
          home: bot.homeSessionId == widget.id,
          picture: (size) =>
              ManagementBotAvatar(picture: bot.avatar, size: size),
        ),
      );
    } catch (_) {
      // The chat itself works without a picture and a name.
    }
  }

  @override
  Widget build(BuildContext context) {
    final request = widget.navigationRequest;
    return ManagementDesktopWebLinks(
      child: ManagementAgentPanel(
        client: widget.client,
        memory: widget.tabs.memory,
        onClose: widget.tabs.showWorkspace,
        onlySessionId: widget.id,
        page: true,
        openPlace: _openPlace(ref),
        onChoose: (chat, title) => _choose(widget.tabs, chat, title),
        composerBuilder: managementComposerDropTarget,
        platform: managementDesktopChatPlatform(
          ref,
          widget.client,
          openChat: (chat, title) => widget.tabs.open(chat, label: title),
          identity: _identity,
          pairComputers: () => unawaited(
            openSettingsDialog(context, initialSectionId: 'peerAccess'),
          ),
        ),
        navigationTarget: request == null
            ? null
            : (request: request, id: widget.id),
      ),
    );
  }
}
