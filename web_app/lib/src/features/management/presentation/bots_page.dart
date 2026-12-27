import 'dart:async';
import 'dart:typed_data';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_management_ui/management_bots.dart';
import 'package:alera_mobile/management_client.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/context_menu.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/management/application/management_access.dart';
import 'package:alera_web/src/features/management/presentation/bot_list.dart';
import 'package:alera_web/src/features/management/presentation/group_chat_page.dart';
import 'package:alera_web/src/features/management/presentation/management_unavailable.dart';
import 'package:alera_web/src/features/workbench/application/terminal_transfer.dart';
import 'package:alera_web/src/features/workbench/presentation/choice_dialog.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The Bots of the Host beside the chat or the schedules of the chosen one.
class const BotsPage({
  super.key,
  required final String runtimeId,

  /// A chat to show at first, from the group chat.
  final String? chatId,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<BotsPage> createState() => _BotsPageState();
}

class _BotsPageState extends ConsumerState<BotsPage> {
  static const _refreshEvery = Duration(seconds: 4);
  static const _listWidth = 300.0;

  /// Below this the list gives way to the chat.
  static const _bothWidth = 720.0;

  late final _access = managementAccessProvider(widget.runtimeId);
  late final ManagementBotsController _controller;
  late final Timer _poll;
  late String? _wantedChat = widget.chatId;
  String? _botId;
  String? _chatId;

  /// Where the last click was, for the menus of the shared list.
  Offset _pointer = Offset.zero;

  @override
  void initState() {
    super.initState();
    _controller = ManagementBotsController(
      ref.read(_access.notifier).client,
      hostChoosesAgent: true,
    )..addListener(_changed);
    _poll = Timer.periodic(_refreshEvery, (_) => _refresh());
    WidgetsBinding.instance.addPostFrameCallback((_) => _refresh());
  }

  @override
  void dispose() {
    _poll.cancel();
    _controller
      ..removeListener(_changed)
      ..dispose();
    super.dispose();
  }

  void _changed() {
    if (!mounted) return;
    setState(() {
      final wanted = _wantedChat;
      if (wanted == null || !_controller.loaded) return;
      _wantedChat = null;
      _botId = _controller.bots
          .where((bot) => bot.sessionIds.contains(wanted))
          .firstOrNull
          ?.id;
      _chatId = _botId == null ? null : wanted;
    });
  }

  void _refresh() {
    if (!mounted || !ref.read(_access).connected) return;
    unawaited(_controller.loaded ? _controller.refresh() : _controller.load());
  }

  ManagementBot? get _bot =>
      _controller.bots.where((bot) => bot.id == _botId).firstOrNull;

  void _show(String? bot, {String? chat}) => setState(() {
    _botId = bot;
    _chatId = chat;
  });

  void _back() {
    _controller.clearError();
    _show(null);
  }

  Future<void> _open(
    ManagementBot bot,
    Future<String?> Function() prepare,
  ) async {
    if (!await _settlePurpose(bot)) return;
    final chat = await prepare();
    if (mounted && chat != null) _show(bot.id, chat: chat);
  }

  /// With read access only, nothing is ever created.
  void _openChat(ManagementBot bot, String? chat, {required bool canControl}) {
    if (bot.archived) return;
    if (canControl) {
      unawaited(
        _open(
          bot,
          () => chat == null
              ? _controller.openHome(bot.id)
              : _controller.openChat(bot.id, chat),
        ),
      );
      return;
    }
    final id = chat ?? bot.homeSessionId;
    if (id != null && _controller.chats.containsKey(id)) {
      _show(bot.id, chat: id);
    } else {
      _controller.report('This chat has not started yet.');
    }
  }

  /// The Host already added the new chat to this Bot.
  Future<void> _showFork(ManagementBot bot, String chat) async {
    await _controller.refresh();
    if (mounted && _botId == bot.id) _show(bot.id, chat: chat);
  }

  /// Earlier versions promised that this text is never sent.
  Future<bool> _settlePurpose(ManagementBot bot) async {
    if (!bot.needsPurposeChoice) return true;
    final shares = await showMobileBotPurposeChoice(context, bot.purpose);
    if (!mounted || shares == null) return false;
    await _controller.setSharesPurpose(bot.id, shares: shares);
    return mounted;
  }

  Future<void> _edit([ManagementBot? original]) async {
    final agents = await _controller.availableProviders();
    if (!mounted) return;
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
    if (!mounted || draft == null) return;
    if (original != null) {
      await _controller.edit(original.id, draft);
      return;
    }
    final chat = await _controller.create(draft);
    final owner = _controller.bots
        .where((bot) => bot.sessionIds.contains(chat))
        .firstOrNull;
    if (mounted && owner != null) _show(owner.id, chat: chat);
  }

  Future<bool> _confirm(String title, String message) => confirmAction(
    context,
    title: managementText(context, title),
    message: managementText(context, message),
    action: managementText(context, title),
  );

  MenuEntry _entry(
    String label,
    IconData icon,
    Future<void> Function() action,
  ) => .new(
    label: managementText(context, label),
    icon: icon,
    onSelected: () => unawaited(action()),
  );

  void _botMenu(ManagementBot bot) => unawaited(
    showContextMenu(context, _pointer, [
      if (!bot.archived) ...[
        _entry(
          'New Chat',
          LucideIcons.plus,
          () => _open(bot, () => _controller.newChat(bot.id)),
        ),
        _entry('Schedules', LucideIcons.clock, () async {
          if (await _settlePurpose(bot)) _show(bot.id);
        }),
        _entry('Edit Bot', LucideIcons.pencil, () => _edit(bot)),
        _entry(
          bot.pinned ? 'Unpin Bot' : 'Pin Bot',
          bot.pinned ? LucideIcons.pinOff : LucideIcons.pin,
          () => _controller.setPinned(bot.id, pinned: !bot.pinned),
        ),
        if (!_controller.isLead(bot)) MenuEntry.divider,
      ],
      if (bot.archived || !_controller.isLead(bot))
        _entry(
          bot.archived ? 'Restore Bot' : 'Archive Bot',
          bot.archived ? LucideIcons.archiveRestore : LucideIcons.archive,
          () => _controller.setArchived(bot.id, archived: !bot.archived),
        ),
      if (!_controller.isLead(bot))
        _entry('Delete Bot', LucideIcons.trash2, () async {
          if (await _confirm(
            'Delete Bot',
            'The Bot is removed and the chats made for it are archived. Chats linked by an earlier version stay in Management Agent. No project files are deleted.',
          )) {
            await _controller.remove(bot.id);
          }
        }),
    ]),
  );

  void _chatMenu(ManagementBot bot, String chat) {
    final known = _controller.chats[chat];
    unawaited(
      showContextMenu(context, _pointer, [
        if (known != null) ...[
          if (chat != bot.homeSessionId)
            _entry('Rename Chat', LucideIcons.pencil, () async {
              final title = await showMobileBotChatRename(context, known.title);
              if (title != null) await _controller.renameChat(chat, title);
            }),
          _entry(
            'Change Agent',
            LucideIcons.arrowLeftRight,
            () => _changeAgent(known),
          ),
        ],
        _entry('Remove Chat', LucideIcons.trash2, () => _removeChat(bot, chat)),
      ]),
    );
  }

  Future<void> _changeAgent(ManagementBotChat chat) async {
    final agents = await _controller.availableProviders();
    if (!mounted) return;
    final agent = await showDialog<Choice<String>>(
      context: context,
      builder: (_) => ChoiceDialog(
        title: managementText(context, 'Change Agent'),
        message: managementText(
          context,
          'The new Agent reads the earlier conversation before it answers. Its model and mode start from their defaults.',
        ),
        choices: [
          for (final id in agents)
            if (id != chat.provider) .new(id, managementBotProviderName(id)),
        ],
      ),
    );
    if (agent != null) await _controller.switchAgent(chat.id, agent.value);
  }

  Future<void> _removeChat(ManagementBot bot, String chat) async {
    if (!await _confirm(
      'Remove Chat',
      'The chat is no longer shown under this Bot. It is archived if it was made for this Bot.',
    )) {
      return;
    }
    await _controller.removeChat(bot.id, chat);
    if (mounted && _chatId == chat) _back();
  }

  Future<List<ManagementAttachment>> _pickFiles() async {
    final files = await ref.read(terminalTransferProvider).choose();
    // Checked before reading, so a large video never fills the memory.
    if (files.any((file) => file.size > ManagementAgentClient.maxUpload)) {
      throw const ManagementAttachmentTooLarge();
    }
    return [for (final file in files) .upload(file.name, await _bytes(file))];
  }

  static Future<Uint8List> _bytes(LocalFile file) async {
    final bytes = BytesBuilder(copy: false);
    await file.read().forEach(bytes.add);
    return bytes.takeBytes();
  }

  @override
  Widget build(BuildContext context) {
    final scope = ref.watch(_access);
    // Loads as soon as the Host agrees instead of at the next tick.
    ref.listen(_access.select((scope) => scope.connected), (_, connected) {
      if (connected) _refresh();
    });
    final access = scope.access;
    if (access == null) {
      return ManagementUnavailable(
        message: scope.message,
        onRefresh: ref.read(_access.notifier).check,
      );
    }
    final canControl = scope.connected && access['canControl'] == true;
    final bot = _bot;
    final chosen = bot == null
        ? null
        : _chosen(bot, access, connected: scope.connected);
    return Material(
      color: AleraTokens.surface,
      child: LayoutBuilder(
        builder: (context, box) => box.maxWidth < _bothWidth
            ? chosen ??
                  _list(connected: scope.connected, canControl: canControl)
            : Row(
                crossAxisAlignment: .stretch,
                children: [
                  SizedBox(
                    width: _listWidth,
                    child: _list(
                      connected: scope.connected,
                      canControl: canControl,
                    ),
                  ),
                  const VerticalDivider(
                    width: 1,
                    color: AleraTokens.borderSubtle,
                  ),
                  Expanded(
                    child:
                        chosen ??
                        AleraEmptyState(
                          icon: LucideIcons.bot,
                          message: managementText(
                            context,
                            'Choose a Bot to chat with it.',
                          ),
                        ),
                  ),
                ],
              ),
      ),
    );
  }

  Widget _chosen(
    ManagementBot bot,
    ManagementJson access, {
    required bool connected,
  }) {
    final canControl = connected && access['canControl'] == true;
    final chat = _chatId;
    if (chat == null) {
      return Column(
        crossAxisAlignment: .stretch,
        children: [
          SizedBox(
            height: AleraWebTokens.headerHeight,
            child: Row(
              children: [
                IconAction(
                  tooltip: managementText(context, 'Close'),
                  icon: LucideIcons.x,
                  onPressed: _back,
                ),
                Expanded(
                  child: Text(
                    '${managementText(context, 'Schedules')} - ${bot.name}',
                    overflow: .ellipsis,
                  ),
                ),
              ],
            ),
          ),
          const Divider(height: 1, color: AleraTokens.borderSubtle),
          Expanded(
            child: Padding(
              padding: const EdgeInsets.all(AleraTokens.space16),
              child: ManagementBotSchedulesView(
                controller: _controller,
                botId: bot.id,
                canEdit: canControl,
                onOpenChat: (chat) =>
                    _openChat(bot, chat, canControl: canControl),
              ),
            ),
          ),
        ],
      );
    }
    final management = ref.read(_access.notifier);
    return ManagementAgentPanel(
      key: ValueKey(chat),
      client: management.client,
      memory: ref.watch(managementDraftsProvider(widget.runtimeId)).bots,
      mobileAccess: access,
      connected: connected,
      onlySessionId: chat,
      onClose: _back,
      platform: ManagementChatPlatform(
        pickFiles: _pickFiles,
        openChat: (id, _) => unawaited(_showFork(bot, id)),
        removeChat: canControl ? () => unawaited(_removeChat(bot, chat)) : null,
        agentIcon: managementAgentIcon,
        identity: ManagementChatIdentity(
          name: bot.name,
          purpose: bot.purpose,
          picture: (size) => Icon(
            managementBotIcons[bot.avatar] ?? managementBotIcons['bot'],
            size: size * 0.7,
          ),
        ),
      ),
    );
  }

  Widget _list({required bool connected, required bool canControl}) => BotList(
    controller: _controller,
    connected: connected,
    canControl: canControl,
    onCreate: _edit,
    onOpen: (bot, chat) => _openChat(bot, chat, canControl: canControl),
    onMenu: _botMenu,
    onChatMenu: _chatMenu,
    onPointer: (position) => _pointer = position,
  );
}
