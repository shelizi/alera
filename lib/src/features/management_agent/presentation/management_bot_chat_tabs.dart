import 'dart:async';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera/src/features/management_agent/application/management_bot_tabs.dart';
import 'package:alera/src/features/management_agent/application/management_bot_tabs_store.dart';
import 'package:alera/src/features/management_agent/presentation/management_bot_avatar.dart';
import 'package:alera/src/features/management_agent/presentation/management_chat_platform.dart';
import 'package:alera/src/features/management_agent/presentation/management_composer_drop_target.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// The way between the Workspace and the open Bot chat, above the main work
/// area. The chat belongs to no Project, so it is apart from the tabs of the
/// Workspace below. Other chats are chosen in the list beside it.
class ManagementBotTabStrip extends ConsumerWidget {
  const ManagementBotTabStrip({
    super.key,
    required this.covered,
    required this.onShowWorkspace,
    required this.onShowChat,
  });

  /// Another page is on top, so neither side is the current one.
  final bool covered;
  final VoidCallback onShowWorkspace;
  final ValueChanged<String> onShowChat;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final state = ref.watch(managementBotTabsProvider);
    final tabs = ref.read(managementBotTabsProvider.notifier);
    return Material(
      key: const Key('management-bot-tab-strip'),
      color: AleraTokens.surface,
      child: Container(
        width: double.infinity,
        decoration: const BoxDecoration(
          border: Border(bottom: BorderSide(color: AleraTokens.borderSubtle)),
        ),
        child: SingleChildScrollView(
          scrollDirection: Axis.horizontal,
          padding: const EdgeInsets.symmetric(
            horizontal: AleraTokens.space8,
            vertical: AleraTokens.space4,
          ),
          child: Row(
            children: [
              _Tab(
                key: const Key('management-bot-tab-workspace'),
                label: context.tr('Workspace'),
                icon: AleraIcons.terminal,
                selected: !covered && !state.visible,
                onTap: onShowWorkspace,
              ),
              for (final tab in state.tabs)
                _Tab(
                  key: ValueKey('management-bot-tab-${tab.sessionId}'),
                  label: tab.sessionId == ManagementBotTab.roomId
                      ? context.tr('Group Chat')
                      : tab.label.isEmpty
                      ? context.tr('Bot Chat')
                      : tab.label,
                  icon: tab.sessionId == ManagementBotTab.roomId
                      ? AleraIcons.groupChat
                      : AleraIcons.agent,
                  selected:
                      !covered &&
                      state.visible &&
                      tab.sessionId == state.activeId,
                  onTap: () => onShowChat(tab.sessionId),
                  onClose: () => tabs.close(tab.sessionId),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

class _Tab extends StatelessWidget {
  const _Tab({
    super.key,
    required this.label,
    required this.icon,
    required this.selected,
    required this.onTap,
    this.onClose,
  });

  static const double _maxLabelWidth = 180;

  final String label;
  final IconData icon;
  final bool selected;
  final VoidCallback onTap;
  final VoidCallback? onClose;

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
          if (event.buttons == kMiddleMouseButton) onClose?.call();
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
                    Icon(icon, size: 14, color: color),
                    const SizedBox(width: AleraTokens.space6),
                    ConstrainedBox(
                      constraints: const BoxConstraints(
                        maxWidth: _maxLabelWidth,
                      ),
                      child: Tooltip(
                        message: label,
                        child: Text(
                          label,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: Theme.of(context).textTheme.bodySmall
                              ?.copyWith(color: color),
                        ),
                      ),
                    ),
                    if (onClose != null)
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

/// The active Bot chat, filling the main work area.
class ManagementBotChatPage extends ConsumerWidget {
  const ManagementBotChatPage({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final host = ref.watch(runtimeHostClientProvider);
    final state = ref.watch(managementBotTabsProvider);
    final tabs = ref.read(managementBotTabsProvider.notifier);
    final id = state.activeId;
    if (id == null) return const SizedBox.shrink();
    if (id == ManagementBotTab.roomId) {
      final client = ManagementAgentClient(host.runtimeRequest);
      return ManagementAgentPanel(
        key: ValueKey((host, id, state.roomRequest)),
        client: client,
        memory: tabs.pageMemory,
        page: true,
        onClose: () => tabs.close(id),
        onChoose: (chat, title) => _choose(tabs, chat, title),
        composerBuilder: managementComposerDropTarget,
        platform: managementDesktopChatPlatform(ref, client),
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
    return ManagementAgentPanel(
      client: widget.client,
      memory: widget.tabs.memory,
      onClose: () => widget.tabs.close(widget.id),
      onlySessionId: widget.id,
      page: true,
      onChoose: (chat, title) => _choose(widget.tabs, chat, title),
      composerBuilder: managementComposerDropTarget,
      platform: managementDesktopChatPlatform(
        ref,
        widget.client,
        openChat: (chat, title) => widget.tabs.open(chat, label: title),
        identity: _identity,
      ),
      navigationTarget: request == null
          ? null
          : (request: request, id: widget.id),
    );
  }
}
