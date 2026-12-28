import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/management_bots.dart';
import 'package:alera_mobile/management_client.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/context_menu.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/management/application/open_chats.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/application/workbench_place_controller.dart';
import 'package:alera_web/src/features/workbench/presentation/choice_dialog.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// What can be done with the Bots of a Host, shared by the sidebar and the
/// open chats.
class const BotCommands({
  required final BuildContext context,
  required final WidgetRef ref,
  required final String runtimeId,
  required final ManagementBotsController controller,

  /// Without it, nothing is ever created or changed.
  required final bool canControl,

  /// Runs after a chat was opened.
  final VoidCallback? onOpened,
}) {
  void _show(String chat) {
    ref.read(openChatsProvider(runtimeId).notifier).open(chat);
    onOpened?.call();
  }

  Future<void> _open(
    ManagementBot bot,
    Future<String?> Function() prepare,
  ) async {
    if (!await _settlePurpose(bot)) return;
    final chat = await prepare();
    if (context.mounted && chat != null) _show(chat);
  }

  /// Opens [chat], or the first one of [bot].
  void open(ManagementBot bot, [String? chat]) {
    if (bot.archived) return;
    if (canControl) {
      unawaited(
        _open(
          bot,
          () => chat == null
              ? controller.openHome(bot.id)
              : controller.openChat(bot.id, chat),
        ),
      );
      return;
    }
    final id = chat ?? bot.homeSessionId;
    if (id != null && controller.chats.containsKey(id)) {
      _show(id);
    } else {
      controller.report('This chat has not started yet.');
    }
  }

  /// The Host already added the new chat to its Bot.
  Future<void> openFork(String chat) async {
    await controller.refresh();
    if (context.mounted) _show(chat);
  }

  /// Earlier versions promised that this text is never sent.
  Future<bool> _settlePurpose(ManagementBot bot) async {
    if (!bot.needsPurposeChoice) return true;
    final shares = await showMobileBotPurposeChoice(context, bot.purpose);
    if (!context.mounted || shares == null) return false;
    await controller.setSharesPurpose(bot.id, shares: shares);
    return context.mounted;
  }

  Future<void> edit([ManagementBot? original]) async {
    final agents = await controller.availableProviders();
    if (!context.mounted) return;
    final draft = await showDialog<ManagementBotDraft>(
      context: context,
      builder: (_) => Dialog(
        clipBehavior: .antiAlias,
        child: SizedBox(
          width: AleraWebTokens.paletteWidth,
          child: MobileBotEditor(original: original, agents: agents),
        ),
      ),
    );
    if (!context.mounted || draft == null) return;
    if (original != null) {
      await controller.edit(original.id, draft);
      return;
    }
    final chat = await controller.create(draft);
    if (context.mounted && chat != null) _show(chat);
  }

  Future<bool> _confirm(String title, String message) =>
      confirmAction(context, title: title, message: message, action: title);

  MenuEntry _entry(
    String label,
    IconData icon,
    Future<void> Function() action,
  ) => .new(label: label, icon: icon, onSelected: () => unawaited(action()));

  void _close(Iterable<String> chats) {
    if (!context.mounted) return;
    chats.forEach(ref.read(openChatsProvider(runtimeId).notifier).forget);
  }

  void botMenu(ManagementBot bot, Offset position) => unawaited(
    showContextMenu(context, position, [
      if (!bot.archived) ...[
        _entry(
          'New Chat',
          LucideIcons.plus,
          () => _open(bot, () => controller.newChat(bot.id)),
        ),
        // The only chat has no row of its own.
        if (bot.sessionIds.length == 1)
          ..._worktreeEntries(bot, bot.sessionIds.single),
        _entry('Schedules', LucideIcons.clock, () => _schedules(bot)),
        _entry('Edit Bot', LucideIcons.pencil, () => edit(bot)),
        _entry(
          bot.pinned ? 'Unpin Bot' : 'Pin Bot',
          bot.pinned ? LucideIcons.pinOff : LucideIcons.pin,
          () => controller.setPinned(bot.id, pinned: !bot.pinned),
        ),
        if (!controller.isLead(bot)) MenuEntry.divider,
      ],
      if (bot.archived || !controller.isLead(bot))
        _entry(
          bot.archived ? 'Restore Bot' : 'Archive Bot',
          bot.archived ? LucideIcons.archiveRestore : LucideIcons.archive,
          () => controller.setArchived(bot.id, archived: !bot.archived),
        ),
      if (!controller.isLead(bot))
        _entry('Delete Bot', LucideIcons.trash2, () async {
          if (await _confirm(
            'Delete Bot',
            'The Bot is removed and the chats made for it are archived. Chats linked by an earlier version stay in Management Agent. No project files are deleted.',
          )) {
            await controller.remove(bot.id);
            if (!controller.bots.any((other) => other.id == bot.id)) {
              _close(bot.sessionIds);
            }
          }
        }),
    ]),
  );

  void chatMenu(ManagementBot bot, String chat, Offset position) {
    final known = controller.chats[chat];
    unawaited(
      showContextMenu(context, position, [
        if (known != null) ...[
          if (chat != bot.homeSessionId)
            _entry('Rename Chat', LucideIcons.pencil, () async {
              final title = await showMobileBotChatRename(context, known.title);
              if (title != null) await controller.renameChat(chat, title);
            }),
          _entry(
            'Change Agent',
            LucideIcons.arrowLeftRight,
            () => _changeAgent(known),
          ),
        ],
        ..._worktreeEntries(bot, chat),
        _entry('Remove Chat', LucideIcons.trash2, () => removeChat(bot, chat)),
      ]),
    );
  }

  /// The workspace a chat works in, as long as it still exists.
  WorkspaceSummary? _worktreeOf(ManagementBot bot, String chat) {
    final target = bot.worktreesBySession[chat];
    final workspace = ref
        .read(hostCatalogProvider(runtimeId))
        .value
        ?.workspace(target?.workspaceId);
    return target != null &&
            workspace != null &&
            !workspace.isArchived &&
            workspace.projectId == target.projectId &&
            workspace.hostId == target.hostId
        ? workspace
        : null;
  }

  List<MenuEntry> _worktreeEntries(ManagementBot bot, String chat) => [
    _entry(
      'Choose Worktree',
      LucideIcons.gitBranch,
      () => _chooseWorktree(bot, chat),
    ),
    if (_worktreeOf(bot, chat) case final workspace?)
      .new(
        label: 'Go to Worktree',
        icon: LucideIcons.externalLink,
        onSelected: () => _goTo(workspace),
      ),
  ];

  void _goTo(WorkspaceSummary workspace) {
    ref
        .read(workbenchPlaceControllerProvider.notifier)
        .openWorkspace(workspace.id);
    ref.read(currentWorkbenchViewProvider.notifier).show(.workspace);
    onOpened?.call();
  }

  Future<void> _chooseWorktree(ManagementBot bot, String chat) async {
    final catalog = ref.read(hostCatalogProvider(runtimeId)).value;
    if (catalog == null) return;
    final chosen = await showDialog<Choice<WorkspaceSummary?>>(
      context: context,
      builder: (_) => ChoiceDialog(
        title: 'Choose a Project and Worktree',
        message:
            'The files of this worktree can be mentioned with @ in the chat.',
        current: _worktreeOf(bot, chat),
        choices: [
          if (bot.worktreesBySession.containsKey(chat))
            const .new(null, 'Clear Worktree'),
          for (final project in catalog.projects)
            for (final workspace in catalog.workspacesOf(project.id))
              .new(
                workspace,
                '${project.name} / ${workspace.name}',
                detail: workspace.path,
              ),
        ],
      ),
    );
    if (chosen == null) return;
    final workspace = chosen.value;
    await controller.setWorktree(
      bot.id,
      chat,
      workspace == null
          ? null
          : .new(
              projectId: workspace.projectId,
              workspaceId: workspace.id,
              hostId: workspace.hostId,
              instanceId: workspace.instanceId,
            ),
    );
  }

  Future<void> _changeAgent(ManagementBotChat chat) async {
    final agents = await controller.availableProviders();
    if (!context.mounted) return;
    final agent = await showDialog<Choice<String>>(
      context: context,
      builder: (_) => ChoiceDialog(
        title: context.tr('Change Agent'),
        message: context.tr(
          'The new Agent reads the earlier conversation before it answers. Its model and mode start from their defaults.',
        ),
        choices: [
          for (final id in agents)
            if (id != chat.provider) .new(id, managementBotProviderName(id)),
        ],
      ),
    );
    if (agent != null) await controller.switchAgent(chat.id, agent.value);
  }

  Future<void> removeChat(ManagementBot bot, String chat) async {
    if (!await _confirm(
      'Remove Chat',
      'The chat is no longer shown under this Bot. It is archived if it was made for this Bot.',
    )) {
      return;
    }
    await controller.removeChat(bot.id, chat);
    if (controller.botOf(chat) == null) _close([chat]);
  }

  Future<void> _schedules(ManagementBot bot) async {
    if (!await _settlePurpose(bot) || !context.mounted) return;
    await showDialog<void>(
      context: context,
      builder: (dialog) => Dialog(
        clipBehavior: .antiAlias,
        child: SizedBox(
          width: AleraWebTokens.paletteWidth,
          height: AleraWebTokens.paletteHeight,
          child: Column(
            crossAxisAlignment: .stretch,
            children: [
              Padding(
                padding: const EdgeInsets.only(
                  left: AleraTokens.space16,
                  right: AleraTokens.space8,
                ),
                child: SizedBox(
                  height: AleraWebTokens.headerHeight,
                  child: Row(
                    children: [
                      Expanded(
                        child: Text(
                          '${dialog.tr('Schedules')} - ${bot.name}',
                          overflow: .ellipsis,
                          style: Theme.of(dialog).textTheme.titleSmall,
                        ),
                      ),
                      IconAction(
                        tooltip: 'Close',
                        icon: LucideIcons.x,
                        onPressed: () => Navigator.of(dialog).pop(),
                      ),
                    ],
                  ),
                ),
              ),
              const Divider(height: 1, color: AleraTokens.borderSubtle),
              Expanded(
                child: Padding(
                  padding: const EdgeInsets.all(AleraTokens.space16),
                  child: ManagementBotSchedulesView(
                    controller: controller,
                    botId: bot.id,
                    canEdit: canControl,
                    onOpenChat: (chat) {
                      Navigator.of(dialog).pop();
                      open(bot, chat);
                    },
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
