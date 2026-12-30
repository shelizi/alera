import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_management_ui/management_bots.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/feedback/alera_empty_state.dart';
import 'package:alera_mobile/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera_mobile/src/design_system/menus/alera_action_sheet.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/management_agent/infra/mobile_management_file_export.dart';
import 'package:alera_mobile/src/features/management_agent/infra/mobile_clipboard_pictures.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_agent_icon.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_bot_dialogs.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_bot_list.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_chat_files.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_gate.dart';
import 'package:flutter/material.dart';

export 'package:alera_mobile/src/features/management_agent/domain/mobile_management_policy.dart'
    show mobileBotsCapability;

enum _BotAction {
  newChat('New Chat', Icons.add),
  schedules('Schedules', Icons.schedule),
  edit('Edit Bot', Icons.edit_outlined),
  pin('Pin Bot', Icons.push_pin_outlined),
  unpin('Unpin Bot', Icons.push_pin),
  archive('Archive Bot', Icons.archive_outlined),
  restore('Restore Bot', Icons.unarchive_outlined),
  delete('Delete Bot', Icons.delete_outline);

  _BotAction(this.label, this.icon);
  final String label;
  final IconData icon;
}

enum _ChatAction {
  rename('Rename Chat', Icons.edit_outlined),
  changeAgent('Change Agent', Icons.swap_horiz),
  remove('Remove Chat', Icons.delete_outline);

  _ChatAction(this.label, this.icon);
  final String label;
  final IconData icon;
}

/// Bots of a paired Host: the list, one chat, or the schedules of one Bot.
/// They share one page, so access is verified once for all of them.
class MobileBotsScreen extends StatefulWidget {
  const MobileBotsScreen({
    super.key,
    required this.host,
    required this.memory,
    this.onRoomMessage,
  });
  final PairedHostProfile host;
  final ManagementSessionMemory memory;

  /// Leads to a message of the group chat, which is on another page.
  final ValueChanged<String>? onRoomMessage;
  @override
  State<MobileBotsScreen> createState() => _MobileBotsScreenState();
}

class _MobileBotsScreenState extends State<MobileBotsScreen> {
  final _gate = GlobalKey<MobileManagementGateState>();
  late final _controller = ManagementBotsController(
    MobileBotsClient(
      (type, payload, timeout) =>
          _gate.currentState?.requestCurrent(type, payload, timeout) ??
          Future.error(StateError('The page was closed.')),
      () => _gate.currentState?.access,
    ),
    hostChoosesAgent: true,
    changes: _changes.stream,
  )..addListener(_changed);
  // The page is built before the access that tells of changes.
  final _changes = StreamController<String?>.broadcast();
  StreamSubscription<String?>? _followed;
  Timer? _poll;
  Object? _connection;
  bool _showArchived = false;
  String? _botId;
  String? _chatId;

  @override
  void initState() {
    super.initState();
    _poll = Timer.periodic(ManagementBotsController.pollEvery, (_) {
      if (_connection != null) unawaited(_controller.poll());
    });
  }

  @override
  void dispose() {
    _poll?.cancel();
    unawaited(_followed?.cancel());
    unawaited(_changes.close());
    _controller
      ..removeListener(_changed)
      ..dispose();
    super.dispose();
  }

  void _changed() {
    if (mounted) setState(() {});
  }

  void _refresh() {
    if (!mounted || _connection == null) return;
    unawaited(_controller.sync());
  }

  /// Loads as soon as a connection is authorized instead of at the next tick.
  void _connected(MobileManagementScope scope) {
    _followed ??= scope.botChanges.listen(_changes.add);
    final next = scope.connected && scope.access != null
        ? scope.connection
        : null;
    if (identical(next, _connection)) return;
    _connection = next;
    _controller.shown = next != null;
    if (next != null) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _refresh());
    }
  }

  ManagementBot? get _bot =>
      _controller.bots.where((bot) => bot.id == _botId).firstOrNull;

  void _show(String bot, {String? chat}) => setState(() {
    _botId = bot;
    _chatId = chat;
  });

  void _back() {
    _controller.clearError();
    setState(() {
      _botId = null;
      _chatId = null;
    });
  }

  Future<void> _open(
    ManagementBot bot,
    Future<String?> Function() prepare,
  ) async {
    if (!await _settlePurpose(bot)) return;
    final chat = await prepare();
    if (mounted && chat != null) _show(bot.id, chat: chat);
  }

  /// Read-only phones see what exists and never create anything.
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
    final draft = await Navigator.of(context).push<ManagementBotDraft>(
      MaterialPageRoute(
        fullscreenDialog: true,
        builder: (_) => MobileBotEditor(original: original, agents: agents),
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

  Future<bool> _confirm(String title, String message) async =>
      await showDialog<bool>(
        context: context,
        builder: (context) => AleraConfirmDialog(
          title: managementText(context, title),
          message: managementText(context, message),
          confirmLabel: managementText(context, title),
          cancelLabel: managementText(context, 'Cancel'),
          destructive: true,
        ),
      ) ??
      false;

  Future<void> _botMenu(ManagementBot bot) async {
    final action = await showAleraActionSheet<_BotAction>(
      context,
      entries: [
        for (final action in [
          if (!bot.archived) ...[
            _BotAction.newChat,
            _BotAction.schedules,
            _BotAction.edit,
            bot.pinned ? _BotAction.unpin : _BotAction.pin,
          ],
          if (bot.archived)
            _BotAction.restore
          else if (!_controller.isLead(bot))
            _BotAction.archive,
          if (!_controller.isLead(bot)) _BotAction.delete,
        ])
          AleraActionSheetEntry(
            value: action,
            label: managementText(context, action.label),
            leading: Icon(action.icon),
          ),
      ],
    );
    if (!mounted || action == null) return;
    switch (action) {
      case _BotAction.newChat:
        await _open(bot, () => _controller.newChat(bot.id));
      case _BotAction.schedules:
        if (await _settlePurpose(bot)) _show(bot.id);
      case _BotAction.edit:
        await _edit(bot);
      case _BotAction.pin || _BotAction.unpin:
        await _controller.setPinned(bot.id, pinned: action == _BotAction.pin);
      case _BotAction.archive || _BotAction.restore:
        await _controller.setArchived(
          bot.id,
          archived: action == _BotAction.archive,
        );
      case _BotAction.delete:
        if (await _confirm(
          'Delete Bot',
          'The Bot is removed and the chats made for it are archived. Chats linked by an earlier version stay in Management Agent. No project files are deleted.',
        )) {
          await _controller.remove(bot.id);
        }
    }
  }

  Future<void> _chatMenu(ManagementBot bot, String chat) async {
    final known = _controller.chats[chat];
    final action = await showAleraActionSheet<_ChatAction>(
      context,
      entries: [
        for (final action in [
          if (known != null) ...[_ChatAction.rename, _ChatAction.changeAgent],
          _ChatAction.remove,
        ])
          AleraActionSheetEntry(
            value: action,
            label: managementText(context, action.label),
            leading: Icon(action.icon),
          ),
      ],
    );
    if (!mounted || action == null) return;
    switch (action) {
      case _ChatAction.rename:
        final title = await showMobileBotChatRename(context, known!.title);
        if (title != null) await _controller.renameChat(chat, title);
      case _ChatAction.changeAgent:
        final agents = await _controller.availableProviders();
        if (!mounted) return;
        final agent = await showMobileBotAgentChoice(context, [
          for (final id in agents)
            if (id != known?.provider) id,
        ]);
        if (agent != null) await _controller.switchAgent(chat, agent);
      case _ChatAction.remove:
        await _removeChat(bot, chat);
    }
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

  @override
  Widget build(BuildContext context) => PopScope(
    canPop: _botId == null,
    onPopInvokedWithResult: (popped, _) {
      if (!popped) _back();
    },
    child: MobileManagementGate(
      key: _gate,
      host: widget.host,
      memory: widget.memory,
      capability: mobileBotsCapability,
      unsupportedMessage: 'Update Alera on the computer to use Bots here.',
      builder: (context, scope) {
        _connected(scope);
        final canControl =
            scope.connected && scope.access?['canControl'] == true;
        final bot = _bot;
        final chat = _chatId;
        return Scaffold(
          appBar: AppBar(
            title: Text(
              bot == null
                  ? managementText(context, 'Bots')
                  : chat == null
                  ? '${managementText(context, 'Schedules')} · ${bot.name}'
                  : mobileBotChatLabel(context, bot, _controller.chats[chat]),
              overflow: TextOverflow.ellipsis,
            ),
            actions: [
              if (bot == null && scope.access != null)
                IconButton(
                  tooltip: managementText(
                    context,
                    _showArchived ? 'Show Active Only' : 'Show Archived',
                  ),
                  isSelected: _showArchived,
                  icon: const Icon(Icons.archive_outlined),
                  selectedIcon: const Icon(Icons.archive),
                  onPressed: () =>
                      setState(() => _showArchived = !_showArchived),
                ),
              // A chat that is shown has these in its own menu.
              if (bot != null &&
                  chat != null &&
                  canControl &&
                  _controller.chats[chat] == null)
                IconButton(
                  tooltip: managementText(context, 'Chat Actions'),
                  icon: const Icon(Icons.more_vert),
                  onPressed: () => unawaited(_chatMenu(bot, chat)),
                ),
            ],
          ),
          floatingActionButton: bot == null && canControl && _controller.canAdd
              ? FloatingActionButton.extended(
                  key: const Key('mobile-bot-new'),
                  onPressed: () => unawaited(_edit()),
                  icon: const Icon(Icons.add),
                  label: const ManagementText('New Bot'),
                )
              : null,
          body: SafeArea(child: _body(context, scope, bot, canControl)),
        );
      },
    ),
  );

  Widget _body(
    BuildContext context,
    MobileManagementScope scope,
    ManagementBot? bot,
    bool canControl,
  ) {
    final access = scope.access;
    if (access == null) return MobileManagementUnavailable(scope: scope);
    final chat = _chatId;
    final error = _controller.error;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        // The schedules view explains its own problems.
        if (error != null && (bot == null || chat != null))
          MaterialBanner(
            content: ManagementText(error),
            actions: [
              TextButton(
                onPressed: _controller.clearError,
                child: const ManagementText('Close'),
              ),
            ],
          ),
        // A chat says so itself.
        if (!scope.connected && chat == null)
          const Padding(
            padding: EdgeInsets.all(AleraTokens.spaceSm),
            child: ManagementText('Reconnecting to the computer…'),
          )
        else if (bot == null && !canControl)
          const Padding(
            padding: EdgeInsets.all(AleraTokens.spaceLg),
            child: ManagementText(
              'This phone can only read. Allow control in the desktop Management Agent settings to make changes.',
            ),
          ),
        Expanded(
          child: bot != null && chat != null
              ? ManagementAgentPanel(
                  // Kept while the app is in the background or reconnects, or
                  // a photo being chosen and an open edit would be lost.
                  key: ValueKey(chat),
                  client: scope.client,
                  memory: widget.memory,
                  mobileAccess: access,
                  connected: scope.connected,
                  active: scope.active,
                  onlySessionId: chat,
                  onClose: _back,
                  platform: ManagementChatPlatform(
                    sessionChanges: scope.sessionChanges,
                    pickFiles: () => pickMobileChatFiles(context),
                    pastedFiles: supportsMobileClipboardPictures
                        ? pasteMobileClipboardPicture
                        : null,
                    hasPastedFiles: supportsMobileClipboardPictures
                        ? hasMobileClipboardPicture
                        : null,
                    openChat: (id, _) => unawaited(_showFork(bot, id)),
                    openRoomMessage: widget.onRoomMessage,
                    removeChat: canControl
                        ? () => unawaited(_removeChat(bot, chat))
                        : null,
                    exportFile: exportManagementFile,
                    agentIcon: mobileAgentIcon,
                    // The title of the page already names the Bot.
                    identity: ManagementChatIdentity(
                      name: bot.name,
                      purpose: bot.purpose,
                      picture: (size) => Icon(
                        managementBotIcons[bot.avatar] ??
                            managementBotIcons['bot'],
                        size: size * 0.7,
                      ),
                    ),
                  ),
                )
              : bot != null
              ? Padding(
                  padding: const EdgeInsets.all(AleraTokens.spaceLg),
                  child: ManagementBotSchedulesView(
                    controller: _controller,
                    botId: bot.id,
                    canEdit: canControl,
                    onOpenChat: (chat) =>
                        _openChat(bot, chat, canControl: canControl),
                  ),
                )
              : _list(context, canControl),
        ),
      ],
    );
  }

  Widget _list(BuildContext context, bool canControl) {
    if (!_controller.loaded) {
      return _controller.error == null
          ? const Center(child: CircularProgressIndicator())
          : const SizedBox.shrink();
    }
    final bots = listManagementBots(
      _controller.bots,
      _controller.chats,
      sort: ManagementBotSort.smart,
      showArchived: _showArchived,
    );
    if (bots.isEmpty) {
      return AleraEmptyState(
        icon: Icons.smart_toy_outlined,
        title: managementText(context, 'No Bots yet.'),
        message: managementText(
          context,
          'Create a Bot, give it a purpose and chat with it from here. It runs on the paired computer.',
        ),
      );
    }
    return ListView(
      // Room for the button that floats above the last row.
      padding: const EdgeInsets.only(bottom: AleraTokens.space48 * 2),
      children: [
        for (final bot in bots)
          MobileBotTile(
            bot: bot,
            chats: _controller.chats,
            busy: _controller.busyBotId == bot.id,
            onOpen: (chat) => _openChat(bot, chat, canControl: canControl),
            onMenu: canControl ? () => unawaited(_botMenu(bot)) : null,
            onChatMenu: canControl && !bot.archived
                ? (chat) => unawaited(_chatMenu(bot, chat))
                : null,
          ),
      ],
    );
  }
}
