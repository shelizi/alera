import 'dart:async';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/forms/alera_search_field.dart';
import 'package:alera/src/design_system/forms/alera_text_field.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera/src/features/management_agent/application/management_bot_navigation.dart';
import 'package:alera/src/features/management_agent/application/management_bot_tabs.dart';
import 'package:alera/src/features/management_agent/application/management_bot_worktree.dart';
import 'package:alera_management_ui/alera_management_ui.dart' show managementBotChatTitle;
import 'package:alera_management_ui/management_bots.dart';
import 'package:alera/src/features/management_agent/presentation/management_bot_avatar.dart';
import 'package:alera/src/features/management_agent/presentation/management_bot_dialogs.dart';
import 'package:alera/src/features/management_agent/presentation/management_bot_editor_dialog.dart';
import 'package:alera/src/features/management_agent/presentation/management_bot_row.dart';
import 'package:alera/src/features/management_agent/presentation/management_bot_worktree_picker.dart';
import 'package:alera/src/features/management_agent/presentation/management_bots_empty_card.dart';
import 'package:alera/src/features/management_agent/presentation/management_bots_header.dart';
import 'package:alera/src/features/management_agent/presentation/management_chat_platform.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// The Bots section above Projects.
class ManagementBotsPane extends ConsumerWidget {
  const ManagementBotsPane({
    super.key,
    required this.navigation,
    required this.maxListHeight,
    this.worktrees = const [],
    this.isCurrentWorktree,
    this.onOpenWorktree,
  });
  final ManagementBotNavigation navigation;
  final double maxListHeight;
  final List<ManagementBotWorktreeChoice> worktrees;
  final bool Function(ManagementBotWorktree)? isCurrentWorktree;
  final Future<bool> Function(ManagementBotWorktree)? onOpenWorktree;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final host = ref.watch(runtimeHostClientProvider);
    bool current() => identical(ref.read(runtimeHostClientProvider), host);
    return _ManagementBotsSection(
      key: ObjectKey(host),
      visibleChat: ref.watch(
        managementBotTabsProvider.select(
          (state) => state.visible ? state.activeId : null,
        ),
      ),
      client: ManagementAgentClient(host.runtimeRequest),
      workChanges: managementWorkChanges(host),
      maxListHeight: maxListHeight,
      worktrees: worktrees,
      isCurrentWorktree: (target) =>
          current() && (isCurrentWorktree?.call(target) ?? false),
      onOpenWorktree: (target) async =>
          current() && (await onOpenWorktree?.call(target) ?? false),
      onOpen: (id, label) {
        if (current()) navigation.open(host, id, label);
      },
      onNamed: (labels) {
        if (current()) navigation.onChatsNamed?.call(labels);
      },
      onRemoved: (ids) {
        if (current()) navigation.onChatsRemoved?.call(ids);
      },
    );
  }
}

enum _BotAction {
  newChat,
  schedules,
  pauseWorkers,
  resumeWorkers,
  edit,
  pin,
  unpin,
  archive,
  restore,
  delete,
}

enum _ChatAction { rename, changeAgent, chooseWorktree, openWorktree, remove }

class _ManagementBotsSection extends StatefulWidget {
  const _ManagementBotsSection({
    super.key,
    required this.client,
    required this.workChanges,
    required this.visibleChat,
    required this.maxListHeight,
    required this.worktrees,
    required this.isCurrentWorktree,
    required this.onOpenWorktree,
    required this.onOpen,
    required this.onNamed,
    required this.onRemoved,
  });

  final ManagementAgentClient client;
  final Stream<String?> workChanges;
  final String? visibleChat;
  final double maxListHeight;
  final List<ManagementBotWorktreeChoice> worktrees;
  final bool Function(ManagementBotWorktree) isCurrentWorktree;
  final Future<bool> Function(ManagementBotWorktree) onOpenWorktree;
  final void Function(String id, String label) onOpen;
  final ValueChanged<Map<String, String>> onNamed;
  final ValueChanged<List<String>> onRemoved;

  @override
  State<_ManagementBotsSection> createState() => _ManagementBotsSectionState();
}

class _ManagementBotsSectionState extends State<_ManagementBotsSection>
    with WidgetsBindingObserver {
  static const _presenceInterval = Duration(seconds: 4);

  late final _controller = ManagementBotsController(widget.client)
    ..addListener(_changed);
  late final _work = ManagementBotWorkController(
    widget.client,
    widget.workChanges,
  )..addListener(_workChanged);
  Timer? _presence;
  StreamSubscription<String?>? _connections;
  bool _expanded = true;
  bool _searching = false;
  bool _showArchived = false;
  String _query = '';
  ManagementBotSort _sort = ManagementBotSort.manual;
  String? _selectedBot;
  String? _selectedChat;

  /// The chat on screen until the list names its Bot, as after a fork.
  String? _unplacedChat;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    unawaited(_controller.sync());
    _watchPresence();
    // Without an ID the Host was connected, which may be its first answer.
    _connections = widget.workChanges
        .where((bot) => bot == null)
        .listen((_) => unawaited(_controller.sync()));
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _presence?.cancel();
    unawaited(_connections?.cancel());
    _work.dispose();
    _controller
      ..removeListener(_changed)
      ..dispose();
    super.dispose();
  }

  @override
  void didUpdateWidget(_ManagementBotsSection old) {
    super.didUpdateWidget(old);
    if (widget.visibleChat == old.visibleChat) return;
    _selectedChat = _unplacedChat = widget.visibleChat;
    _placeVisibleChat();
  }

  void _placeVisibleChat() {
    final owner = _controller.bots
        .where((bot) => bot.sessionIds.contains(_unplacedChat))
        .firstOrNull;
    if (owner == null) return;
    _selectedBot = owner.id;
    _unplacedChat = null;
  }

  void _workChanged() {
    if (_work.error case final error?) _controller.report(error);
    if (mounted) setState(() {});
  }

  void _changed() {
    if (!mounted) return;
    _work.watch({
      for (final bot in _controller.bots)
        if (!bot.archived) bot.id,
    });
    setState(_placeVisibleChat);
    widget.onNamed({
      for (final bot in _controller.bots)
        for (final chat in bot.sessionIds) chat: _label(bot, chat),
    });
  }

  String _label(ManagementBot bot, String chat) {
    final title = _controller.chats[chat]?.title ?? '';
    if (chat == bot.homeSessionId || title.isEmpty) return bot.name;
    final own = managementBotChatTitle(context, bot.name, title);
    return title.startsWith(bot.name) ? own : '${bot.name} · $own';
  }

  /// Only a change that really happened closes the open chats.
  void _closeRemoved(ManagementBot before) {
    if (!mounted) return;
    final now = _controller.bots
        .where((bot) => bot.id == before.id && !bot.archived)
        .firstOrNull;
    final gone = [
      for (final chat in before.sessionIds)
        if (now == null || !now.sessionIds.contains(chat)) chat,
    ];
    if (gone.isNotEmpty) widget.onRemoved(gone);
  }

  void _watchPresence() {
    _presence ??= Timer.periodic(
      _presenceInterval,
      (_) => unawaited(_controller.sync()),
    );
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.hidden ||
        state == AppLifecycleState.paused) {
      _presence?.cancel();
      _presence = null;
    } else if (state == AppLifecycleState.resumed && _presence == null) {
      _watchPresence();
      unawaited(_controller.sync());
    }
  }

  void _show(String bot, String? chat) {
    if (!mounted || chat == null) return;
    setState(() {
      _selectedBot = bot;
      _selectedChat = chat;
    });
    final owner = _controller.bots.where((item) => item.id == bot).firstOrNull;
    widget.onOpen(chat, owner == null ? '' : _label(owner, chat));
  }

  Future<void> _openBot(ManagementBot bot) async {
    setState(() => _selectedBot = bot.id);
    if (bot.archived || !await _settlePurpose(bot)) return;
    _show(bot.id, await _controller.openHome(bot.id));
  }

  /// Earlier versions promised that this text is never sent.
  Future<bool> _settlePurpose(ManagementBot bot) async {
    if (!bot.needsPurposeChoice) return true;
    final shares = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(context.tr('Share the Purpose With Its Agent?')),
        content: ConstrainedBox(
          constraints: const BoxConstraints(
            maxWidth: AleraTokens.dialogCompactWidth,
          ),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            spacing: AleraTokens.space12,
            children: [
              Text(
                context.tr(
                  'This Bot was saved when its purpose was only a local note. Bots now use it as their instructions.',
                ),
              ),
              Text(bot.purpose),
            ],
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(context.tr('Keep Private')),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(context.tr('Share')),
          ),
        ],
      ),
    );
    if (!mounted || shares == null) return false;
    await _controller.setSharesPurpose(bot.id, shares: shares);
    return mounted;
  }

  Future<void> _openChat(ManagementBot bot, String chat) async {
    if (!await _settlePurpose(bot)) return;
    _show(bot.id, await _controller.openChat(bot.id, chat));
  }

  Future<void> _editBot({ManagementBot? original, bool browse = false}) async {
    final draft = await showDialog<ManagementBotDraft>(
      context: context,
      builder: (_) => ManagementBotEditorDialog(
        original: original,
        browseTemplates: browse,
        loadProviders: _controller.availableProviders,
      ),
    );
    if (!mounted || draft == null) return;
    if (original != null) {
      await _controller.edit(original.id, draft);
      return;
    }
    setState(() => _expanded = true);
    final chat = await _controller.create(draft);
    final owner = _controller.bots
        .where((bot) => bot.sessionIds.contains(chat))
        .firstOrNull;
    if (owner != null) _show(owner.id, chat);
  }

  Future<bool> _confirm(String title, String message, String action) async =>
      await showDialog<bool>(
        context: context,
        builder: (_) => AleraConfirmDialog(
          title: title,
          message: message,
          confirmLabel: action,
          destructive: true,
        ),
      ) ??
      false;

  Future<void> _botAction(ManagementBot bot, _BotAction action) async {
    switch (action) {
      case _BotAction.newChat:
        if (!await _settlePurpose(bot)) return;
        _show(bot.id, await _controller.newChat(bot.id));
      case _BotAction.schedules:
        if (!await _settlePurpose(bot)) return;
        _controller.clearError();
        if (!mounted) return;
        final chat = await showManagementBotSchedules(
          context,
          _controller,
          bot,
        );
        if (chat != null) await _openChat(bot, chat);
      case _BotAction.pauseWorkers || _BotAction.resumeWorkers:
        await _work.setPaused(
          bot.id,
          paused: action == _BotAction.pauseWorkers,
        );
      case _BotAction.edit:
        await _editBot(original: bot);
      case _BotAction.pin || _BotAction.unpin:
        await _controller.setPinned(bot.id, pinned: action == _BotAction.pin);
      case _BotAction.archive || _BotAction.restore:
        await _controller.setArchived(
          bot.id,
          archived: action == _BotAction.archive,
        );
        _closeRemoved(bot);
      case _BotAction.delete:
        if (await _confirm(
          'Delete Bot',
          'The Bot is removed and the chats made for it are archived. Chats linked by an earlier version stay in Management Agent. No project files are deleted.',
          'Delete Bot',
        )) {
          await _controller.remove(bot.id);
          _closeRemoved(bot);
        }
    }
  }

  Future<void> _chatAction(
    ManagementBot bot,
    String chat,
    _ChatAction action,
  ) async {
    switch (action) {
      case _ChatAction.rename:
        final title = await showDialog<String>(
          context: context,
          builder: (_) => _RenameChatDialog(
            title:
                _controller.bots
                    .where((bot) => bot.homeSessionId == chat)
                    .firstOrNull
                    ?.name ??
                _controller.chats[chat]?.title ??
                '',
          ),
        );
        if (title != null) await _controller.renameChat(chat, title);
      case _ChatAction.changeAgent:
        final agent = await showManagementAgentChoice(
          context,
          current: _controller.chats[chat]?.provider,
          load: _controller.availableProviders,
        );
        if (agent != null) await _controller.switchAgent(chat, agent);
      case _ChatAction.chooseWorktree:
        final choice = await showDialog<ManagementBotWorktreeSelection>(
          context: context,
          builder: (_) => ManagementBotWorktreePicker(
            choices: widget.worktrees,
            saved: bot.worktreesBySession[chat],
          ),
        );
        if (!mounted || choice == null) return;
        final target = choice.target;
        if (target != null && !widget.isCurrentWorktree(target)) {
          _controller.report('Worktree is no longer available.');
          return;
        }
        await _controller.setWorktree(bot.id, chat, target);
      case _ChatAction.openWorktree:
        final target = bot.worktreesBySession[chat];
        if (target == null || !await widget.onOpenWorktree(target)) {
          _controller.report('Worktree is no longer available.');
        }
      case _ChatAction.remove:
        if (await _confirm(
          'Remove Chat',
          'The chat is no longer shown under this Bot. It is archived if it was made for this Bot.',
          'Remove Chat',
        )) {
          await _controller.removeChat(bot.id, chat);
          _closeRemoved(bot);
        }
    }
  }

  void _drop(ManagementBot moved, ManagementBot target) {
    setState(() => _sort = ManagementBotSort.manual);
    unawaited(_controller.reorder(moved.id, target.id));
  }

  Widget _botRow(ManagementBot bot) {
    final presence = managementBotPresence(bot, _controller.chats);
    final work = _work.ofBot(bot.id);
    final lead = _controller.isLead(bot);
    final row = ManagementBotRow<_BotAction>(
      key: ValueKey('management-bot-${bot.id}'),
      leading: ManagementBotAvatar(
        picture: bot.avatar,
        presence: presence,
        muted: bot.archived,
      ),
      title: bot.name,
      tooltip: bot.purpose,
      presence: presence,
      selected: bot.id == _selectedBot,
      muted: bot.archived,
      busy: bot.id == _controller.busyBotId,
      trailing: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          if (work != null && (work.paused || work.running > 0))
            Tooltip(
              message: context.tr(
                work.paused ? 'Workers Paused' : 'Active Workers',
              ),
              child: Row(
                children: [
                  Icon(
                    work.paused
                        ? Icons.pause_circle_outline
                        : Icons.engineering_outlined,
                    size: AleraTokens.iconSm,
                    color: work.paused
                        ? AleraTokens.warning
                        : AleraTokens.foregroundMuted,
                  ),
                  if (work.running > 0)
                    Text(
                      '${work.running}',
                      style: Theme.of(context).textTheme.labelSmall,
                    ),
                ],
              ),
            ),
          if (lead)
            Tooltip(
              message: context.tr('The lead of the group chat always stays.'),
              child: const Icon(
                Icons.star_outline,
                size: AleraTokens.iconSm,
                color: AleraTokens.foregroundMuted,
              ),
            ),
          if (bot.pinned)
            const Icon(
              AleraIcons.pin,
              size: AleraTokens.iconSm,
              color: AleraTokens.foregroundFaint,
            ),
        ],
      ),
      onTap: () => unawaited(_openBot(bot)),
      onAction: (action) => unawaited(_botAction(bot, action)),
      actions: [
        if (!bot.archived) ...[
          (
            value: _BotAction.newChat,
            label: 'New Chat',
            icon: AleraIcons.add,
            enabled: true,
          ),
          (
            value: _BotAction.schedules,
            label: 'Schedules',
            icon: Icons.schedule,
            enabled: true,
          ),
          if (work != null)
            (
              value: work.paused
                  ? _BotAction.resumeWorkers
                  : _BotAction.pauseWorkers,
              label: work.paused ? 'Resume Workers' : 'Pause Workers',
              icon: work.paused
                  ? Icons.play_circle_outline
                  : Icons.pause_circle_outline,
              enabled: true,
            ),
          (
            value: _BotAction.edit,
            label: 'Edit Bot',
            icon: AleraIcons.edit,
            enabled: true,
          ),
          (
            value: bot.pinned ? _BotAction.unpin : _BotAction.pin,
            label: bot.pinned ? 'Unpin Bot' : 'Pin Bot',
            icon: bot.pinned ? AleraIcons.pinOff : AleraIcons.pin,
            enabled: true,
          ),
        ],
        if (bot.archived || !lead)
          (
            value: bot.archived ? _BotAction.restore : _BotAction.archive,
            label: bot.archived ? 'Restore Bot' : 'Archive Bot',
            icon: bot.archived ? AleraIcons.unarchive : AleraIcons.archive,
            enabled: true,
          ),
        if (!lead)
          (
            value: _BotAction.delete,
            label: 'Delete Bot',
            icon: AleraIcons.delete,
            enabled: true,
          ),
      ],
    );
    if (bot.archived) return row;
    return DragTarget<ManagementBot>(
      onWillAcceptWithDetails: (details) => details.data.id != bot.id,
      onAcceptWithDetails: (details) => _drop(details.data, bot),
      builder: (context, incoming, _) => DecoratedBox(
        decoration: BoxDecoration(
          border: Border(
            top: BorderSide(
              color: incoming.isEmpty ? Colors.transparent : AleraTokens.info,
            ),
          ),
        ),
        child: Draggable<ManagementBot>(
          data: bot,
          affinity: Axis.vertical,
          feedback: Material(
            type: MaterialType.transparency,
            child: ManagementBotAvatar(
              picture: bot.avatar,
              size: AleraTokens.space32,
            ),
          ),
          child: row,
        ),
      ),
    );
  }

  /// Home opens from the Bot itself, so chats are listed once there is
  /// more than one, or when the user may need the actions of Home.
  Iterable<Widget> _chatRows(ManagementBot bot) sync* {
    if (bot.id != _selectedBot || bot.archived) return;
    for (final id in bot.sessionIds) {
      final home = id == bot.homeSessionId;
      final chat = _controller.chats[id];
      final target = bot.worktreesBySession[id];
      final place = target == null
          ? null
          : resolveManagementBotWorktree(widget.worktrees, target);
      final title = chat?.title ?? '';
      yield ManagementBotRow<_ChatAction>(
        key: ValueKey('management-bot-session-$id'),
        indent: AleraTokens.space20,
        leading: Icon(
          home ? Icons.home_outlined : Icons.chat_bubble_outline,
          size: AleraTokens.iconMd,
          color: AleraTokens.foregroundMuted,
        ),
        title: home
            ? bot.name
            : managementBotChatTitle(context, bot.name, title),
        tooltip: [
          if (home) context.tr('Home Chat'),
          if (chat?.provider case final String provider)
            managementBotProviderName(provider),
          if (place != null) '${place.project.name} / ${place.workspace.name}',
        ].join(' · '),
        presence: chat?.presence ?? ManagementBotPresence.idle,
        selected: id == _selectedChat,
        onTap: () => unawaited(_openChat(bot, id)),
        onAction: (action) => unawaited(_chatAction(bot, id, action)),
        actions: [
          (
            value: _ChatAction.rename,
            label: 'Rename Chat',
            icon: AleraIcons.edit,
            enabled: chat != null,
          ),
          (
            value: _ChatAction.changeAgent,
            label: 'Change Agent',
            icon: AleraIcons.agent,
            enabled: chat != null,
          ),
          (
            value: _ChatAction.chooseWorktree,
            label: 'Choose Worktree',
            icon: AleraIcons.gitBranch,
            enabled: true,
          ),
          (
            value: _ChatAction.openWorktree,
            label: 'Go to Worktree',
            icon: AleraIcons.external,
            enabled: place != null,
          ),
          (
            value: _ChatAction.remove,
            label: 'Remove Chat',
            icon: AleraIcons.archive,
            enabled: true,
          ),
        ],
      );
    }
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final rows = listManagementBots(
      _controller.bots,
      _controller.chats,
      sort: _sort,
      showArchived: _showArchived,
      query: _searching ? _query : '',
    );
    final hasActive = _controller.bots.any((bot) => !bot.archived);
    final error = _controller.error;
    void addBot() => unawaited(_editBot());
    void browse() => unawaited(_editBot(browse: true));
    return Material(
      type: MaterialType.transparency,
      child: Column(
        key: const Key('sidebar-bots-section'),
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          ManagementBotsHeader(
            expanded: _expanded,
            waiting: _controller.bots
                .where(
                  (bot) =>
                      !bot.archived &&
                      managementBotPresence(bot, _controller.chats) ==
                          ManagementBotPresence.needsYou,
                )
                .length,
            searching: _searching,
            canSearch: _controller.bots.isNotEmpty,
            sort: _sort,
            showArchived: _showArchived,
            onToggle: () => setState(() => _expanded = !_expanded),
            onSearch: () => setState(() {
              _searching = !_searching;
              _expanded = true;
              _query = '';
            }),
            onSort: (sort) => setState(() => _sort = sort),
            onShowArchived: () =>
                setState(() => _showArchived = !_showArchived),
            onNewBot: _controller.canAdd ? addBot : null,
            onBrowseTemplates: _controller.canAdd ? browse : null,
          ),
          if (_expanded && widget.maxListHeight > 0)
            ConstrainedBox(
              constraints: BoxConstraints(maxHeight: widget.maxListHeight),
              child: ListView(
                key: const Key('sidebar-bots-scroll'),
                shrinkWrap: true,
                primary: false,
                padding: const EdgeInsets.fromLTRB(
                  AleraTokens.space6,
                  0,
                  AleraTokens.space6,
                  AleraTokens.space6,
                ),
                children: [
                  if (_searching)
                    Padding(
                      padding: const EdgeInsets.only(
                        bottom: AleraTokens.space4,
                      ),
                      child: AleraSearchField(
                        key: const Key('sidebar-bots-search-field'),
                        dense: true,
                        autofocus: true,
                        hintText: 'Search bots and chats',
                        onChanged: (value) => setState(() => _query = value),
                      ),
                    ),
                  if (error != null)
                    _BotsError(
                      message: error,
                      onDismiss: _controller.clearError,
                      onRetry: _controller.loaded
                          ? null
                          : () => unawaited(_controller.load()),
                    ),
                  if (!_controller.loaded && error == null)
                    Text(
                      context.tr('Loading Bots…'),
                      style: theme.textTheme.bodySmall,
                    ),
                  if (_controller.loaded && !hasActive && !_showArchived)
                    ManagementBotsEmptyCard(
                      onNewBot: _controller.canAdd ? addBot : null,
                      onBrowseTemplates: _controller.canAdd ? browse : null,
                    )
                  else if (_controller.loaded && rows.isEmpty)
                    Padding(
                      padding: const EdgeInsets.all(AleraTokens.space6),
                      child: Text(
                        context.tr('No Bots match.'),
                        style: theme.textTheme.bodySmall,
                      ),
                    ),
                  for (final bot in rows) ...[_botRow(bot), ..._chatRows(bot)],
                ],
              ),
            ),
        ],
      ),
    );
  }
}

class _BotsError extends StatelessWidget {
  const _BotsError({
    required this.message,
    required this.onDismiss,
    required this.onRetry,
  });

  final String message;
  final VoidCallback onDismiss;
  final VoidCallback? onRetry;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space6),
    child: Row(
      children: [
        Expanded(
          child: Text(
            context.tr(message),
            style: Theme.of(context).textTheme.bodySmall
                ?.copyWith(color: AleraTokens.error),
          ),
        ),
        TextButton(
          onPressed: onRetry ?? onDismiss,
          child: Text(context.tr(onRetry == null ? 'Dismiss' : 'Retry')),
        ),
      ],
    ),
  );
}

class _RenameChatDialog extends StatefulWidget {
  const _RenameChatDialog({required this.title});
  final String title;

  @override
  State<_RenameChatDialog> createState() => _RenameChatDialogState();
}

class _RenameChatDialogState extends State<_RenameChatDialog> {
  late final _title = TextEditingController(text: widget.title);

  @override
  void dispose() {
    _title.dispose();
    super.dispose();
  }

  void _submit() {
    final value = _title.text.trim();
    if (value.isNotEmpty) Navigator.pop(context, value);
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: Text(context.tr('Rename Chat')),
    content: AleraTextField(
      controller: _title,
      autofocus: true,
      onSubmitted: (_) => _submit(),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: Text(context.tr('Cancel')),
      ),
      FilledButton(onPressed: _submit, child: Text(context.tr('Rename'))),
    ],
  );
}
