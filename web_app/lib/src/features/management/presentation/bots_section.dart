import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/context_menu.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/app/touch_device.dart';
import 'package:alera_web/src/features/management/application/management_access.dart';
import 'package:alera_web/src/features/management/application/open_chats.dart';
import 'package:alera_web/src/features/management/presentation/bot_commands.dart';
import 'package:alera_web/src/features/management/presentation/bot_row.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/presentation/dense_field.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The Bots above the projects, as in the desktop's sidebar. Their chats open
/// over the workspace.
class const BotsSection({
  super.key,
  required final String runtimeId,
  required final double maxListHeight,
  final VoidCallback? onOpened,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<BotsSection> createState() => _BotsSectionState();
}

class _BotsSectionState extends ConsumerState<BotsSection> {
  final _search = TextEditingController();
  bool _searching = false;
  bool _showArchived = false;
  ManagementBotSort _sort = .manual;

  @override
  void dispose() {
    _search.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final scope = ref.watch(managementAccessProvider(widget.runtimeId));
    final controller = ref.watch(managementBotsProvider(widget.runtimeId));
    final open = !ref.watch(
      workbenchLayoutControllerProvider.select(
        (layout) => layout.botsCollapsed,
      ),
    );
    return ListenableBuilder(
      listenable: controller,
      builder: (context, _) {
        final commands = BotCommands(
          context: context,
          ref: ref,
          runtimeId: widget.runtimeId,
          controller: controller,
          canControl: scope.connected && scope.access?['canControl'] == true,
          onOpened: widget.onOpened,
        );
        return Column(
          crossAxisAlignment: .stretch,
          children: [
            _header(commands, open: open),
            if (open)
              if (scope.access == null)
                _Note(
                  scope.message,
                  onRetry: ref
                      .read(managementAccessProvider(widget.runtimeId).notifier)
                      .check,
                )
              else ...[
                if (scope.isSlow) _Note(scope.message),
                ..._content(commands, connected: scope.connected),
              ],
            const Divider(height: 1, color: AleraTokens.borderSubtle),
          ],
        );
      },
    );
  }

  Widget _header(BotCommands commands, {required bool open}) {
    final BotCommands(:controller, :canControl) = commands;
    final waiting = controller.bots
        .where(
          (bot) =>
              !bot.archived &&
              managementBotPresence(bot, controller.chats) == .needsYou,
        )
        .length;
    final text = Theme.of(context).textTheme;
    return Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: AleraTokens.space6,
        vertical: AleraTokens.space4,
      ),
      child: Row(
        children: [
          Expanded(
            child: InkWell(
              borderRadius: .circular(AleraTokens.radiusMd),
              onTap: ref
                  .read(workbenchLayoutControllerProvider.notifier)
                  .toggleBots,
              child: SizedBox(
                height: AleraWebTokens.iconButtonSize,
                child: Row(
                  spacing: AleraTokens.space6,
                  children: [
                    Icon(
                      open ? LucideIcons.chevronDown : LucideIcons.chevronRight,
                      size: AleraTokens.space16,
                      color: AleraTokens.foregroundMuted,
                    ),
                    Flexible(
                      child: Tr(
                        'Bots',
                        overflow: .ellipsis,
                        style: text.labelLarge?.copyWith(
                          color: AleraTokens.foreground,
                          fontWeight: .w600,
                        ),
                      ),
                    ),
                    if (waiting > 0)
                      Tooltip(
                        message: context.tr('Needs You'),
                        child: Text(
                          '$waiting',
                          style: text.labelSmall?.copyWith(
                            color: AleraTokens.warning,
                          ),
                        ),
                      ),
                  ],
                ),
              ),
            ),
          ),
          if (controller.bots.isNotEmpty) ...[
            IconAction(
              tooltip: 'Search Bots',
              icon: _searching ? LucideIcons.searchX : LucideIcons.search,
              size: AleraWebTokens.iconButtonSize,
              onPressed: () => setState(() {
                _searching = !_searching;
                _search.clear();
              }),
            ),
            Builder(
              builder: (button) => IconAction(
                tooltip: 'Bot Options',
                icon: LucideIcons.slidersHorizontal,
                size: AleraWebTokens.iconButtonSize,
                onPressed: () => unawaited(showMenuBelow(button, _options())),
              ),
            ),
          ],
          IconAction(
            tooltip: 'New Bot',
            icon: LucideIcons.plus,
            size: AleraWebTokens.iconButtonSize,
            onPressed: canControl && controller.canAdd
                ? () => unawaited(commands.edit())
                : null,
          ),
        ],
      ),
    );
  }

  List<MenuEntry> _options() => [
    for (final (sort, label) in const [
      (ManagementBotSort.manual, 'Sort Manually'),
      (ManagementBotSort.smart, 'Sort by Attention and Activity'),
      (ManagementBotSort.name, 'Sort by Name'),
    ])
      .checked(
        label: label,
        checked: _sort == sort,
        onSelected: () => setState(() => _sort = sort),
      ),
    MenuEntry.divider,
    .checked(
      label: 'Show Archived',
      checked: _showArchived,
      onSelected: () => setState(() => _showArchived = !_showArchived),
    ),
  ];

  List<Widget> _content(BotCommands commands, {required bool connected}) {
    final BotCommands(:controller, :canControl) = commands;
    final bots = listManagementBots(
      controller.bots,
      controller.chats,
      sort: _sort,
      showArchived: _showArchived,
      query: _search.text,
    );
    final shown = ref.watch(shownChatProvider(widget.runtimeId));
    final error = controller.error;
    return [
      if (error != null)
        _Note(error, isError: true, onClose: controller.clearError)
      else if (connected && !canControl)
        const _Note(
          'This browser can only read. Allow control in the desktop Management Agent settings to make changes.',
        ),
      if (_searching)
        Padding(
          padding: const EdgeInsets.fromLTRB(
            AleraTokens.space12,
            0,
            AleraTokens.space12,
            AleraTokens.space4,
          ),
          child: DenseField(
            controller: _search,
            hintText: 'Search Bots',
            onChanged: (_) => setState(() {}),
          ),
        ),
      if (!controller.loaded)
        if (error == null) const _Note('Loading') else const SizedBox.shrink()
      else if (bots.isEmpty)
        _Note(_search.text.isEmpty ? 'No Bots yet.' : 'No Bots found.')
      else
        ConstrainedBox(
          constraints: BoxConstraints(maxHeight: widget.maxListHeight),
          child: ListView(
            shrinkWrap: true,
            padding: const EdgeInsets.fromLTRB(
              AleraTokens.space6,
              0,
              AleraTokens.space6,
              AleraTokens.space6,
            ),
            children: [for (final bot in bots) ..._rows(commands, bot, shown)],
          ),
        ),
    ];
  }

  Iterable<Widget> _rows(
    BotCommands commands,
    ManagementBot bot,
    String? shown,
  ) sync* {
    final BotCommands(:controller, :canControl) = commands;
    final chats = bot.sessionIds;
    final chosen = chats.contains(shown);
    final row = BotRow(
      key: ValueKey('bot-${bot.id}'),
      leading: Icon(
        managementBotIcons[bot.avatar] ?? managementBotIcons['bot'],
        size: AleraTokens.space16,
        color: AleraTokens.foregroundMuted,
      ),
      title: bot.name,
      presence: managementBotPresence(bot, controller.chats),
      tooltip: bot.purpose,
      selected: chosen,
      busy: controller.busyBotId == bot.id,
      pinned: bot.pinned,
      muted: bot.archived,
      onTap: () => commands.open(bot),
      onMenu: canControl ? (at) => commands.botMenu(bot, at) : null,
    );
    yield canControl && _sort == .manual && _search.text.isEmpty
        ? DragTarget<ManagementBot>(
            onWillAcceptWithDetails: (drag) => drag.data.id != bot.id,
            onAcceptWithDetails: (drag) =>
                unawaited(controller.reorder(drag.data.id, bot.id)),
            builder: (_, over, _) => DecoratedBox(
              decoration: BoxDecoration(
                border: Border(
                  top: BorderSide(
                    color: over.isEmpty
                        ? Colors.transparent
                        : AleraTokens.accent,
                  ),
                ),
              ),
              child: Draggable(
                // A finger scrolls the list.
                maxSimultaneousDrags: isTouchDevice ? 0 : null,
                data: bot,
                feedback: _DraggedBot(bot.name),
                child: row,
              ),
            ),
          )
        : row;
    // The chats of a Bot are listed while one of them is on screen.
    if (!chosen) return;
    final catalog = ref.watch(hostCatalogProvider(widget.runtimeId)).value;
    for (final id in chats) {
      final chat = controller.chats[id];
      final home = id == bot.homeSessionId;
      final worktree = commands.worktreeOf(bot, id);
      final project = worktree == null
          ? null
          : catalog?.projects
                .where((project) => project.id == worktree.projectId)
                .firstOrNull;
      yield BotRow(
        key: ValueKey('bot-chat-$id'),
        leading: Icon(
          home ? LucideIcons.house : LucideIcons.messageSquare,
          size: AleraWebTokens.iconMd,
          color: AleraTokens.foregroundFaint,
        ),
        title: home
            ? bot.name
            : managementBotChatTitle(context, bot.name, chat?.title ?? ''),
        tooltip: [
          if (home) context.tr('Home Chat'),
          if (chat?.provider case final provider?)
            managementBotProviderName(provider),
          if (worktree != null) [?project?.name, worktree.name].join(' / '),
        ].join(' · '),
        presence: chat?.presence ?? .idle,
        selected: id == shown,
        indent: AleraTokens.space20,
        onTap: () => commands.open(bot, id),
        onMenu: canControl ? (at) => commands.chatMenu(bot, id, at) : null,
      );
    }
  }
}

class const _DraggedBot(final String name) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Material(
    color: AleraTokens.surfaceElevated,
    borderRadius: .circular(AleraTokens.radiusMd),
    child: Padding(
      padding: const EdgeInsets.all(AleraTokens.space8),
      child: Text(name),
    ),
  );
}

class const _Note(
  final String message, {
  final bool isError = false,
  final VoidCallback? onClose,
  final VoidCallback? onRetry,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(
      AleraTokens.space12,
      0,
      AleraTokens.space6,
      AleraTokens.space8,
    ),
    child: Row(
      crossAxisAlignment: .start,
      children: [
        Expanded(
          child: Tr(
            message,
            style: Theme.of(context).textTheme.bodySmall?.copyWith(
              color: isError ? AleraTokens.error : AleraTokens.foregroundMuted,
            ),
          ),
        ),
        if (onClose != null)
          IconAction(
            tooltip: 'Close',
            icon: LucideIcons.x,
            size: AleraTokens.space24,
            iconSize: AleraTokens.iconSm,
            onPressed: onClose,
          ),
        if (onRetry != null)
          IconAction(
            tooltip: 'Refresh',
            icon: LucideIcons.refreshCw,
            size: AleraTokens.space24,
            iconSize: AleraTokens.iconSm,
            onPressed: onRetry,
          ),
      ],
    ),
  );
}
