import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'management_localizations.dart';
import 'management_room_entry.dart';
import 'management_rooms_controller.dart';
import 'management_suggestions.dart';
import 'management_transcript_line.dart';

/// The group chat of a project, or everything that happens in all of them.
class ManagementRoomView extends StatefulWidget {
  const ManagementRoomView({
    super.key,
    required this.controller,
    required this.drafts,
    this.canControl = true,
    this.canDecide = true,
    this.touch = false,
    this.onOpenRoom,
    this.onOpenChat,
    this.openWorker,
  });
  final ManagementRoomsController controller;

  /// Unsent text by project, kept while the view is closed.
  final Map<String, String> drafts;
  final bool canControl;

  /// Whether results can be accepted and workers stopped from here.
  final bool canDecide;
  final bool touch;
  final ValueChanged<String>? onOpenRoom;

  /// Shows the chat in which a Bot answers this group.
  final ValueChanged<String>? onOpenChat;
  final Future<bool> Function(ManagementAssignment worker)? openWorker;

  @override
  State<ManagementRoomView> createState() => _ManagementRoomViewState();
}

class _ManagementRoomViewState extends State<ManagementRoomView> {
  final _draft = TextEditingController();
  final _focus = FocusNode();
  final _scroll = ScrollController();
  String? _room;
  ManagementRoomTarget? _target;
  ManagementRoomMessage? _replyTo;
  List<ManagementRoomTarget> _offered = const [];
  int _selected = 0;
  bool _dismissed = false;
  bool _sending = false;
  bool _workerGone = false;

  ManagementRoomsController get _rooms => widget.controller;

  @override
  void initState() {
    super.initState();
    _draft.addListener(_draftChanged);
    _scroll.addListener(_scrolled);
    _rooms.addListener(_changed);
    _enter();
  }

  @override
  void didUpdateWidget(ManagementRoomView old) {
    super.didUpdateWidget(old);
    if (identical(old.controller, widget.controller)) return;
    old.controller.removeListener(_changed);
    _rooms.addListener(_changed);
    _enter();
  }

  @override
  void dispose() {
    _rooms.removeListener(_changed);
    _draft.dispose();
    _focus.dispose();
    _scroll.dispose();
    super.dispose();
  }

  void _enter() {
    final id = _room = _rooms.roomId;
    _target = null;
    _replyTo = null;
    _workerGone = false;
    final text = widget.drafts[id] ?? '';
    _draft.value = TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: text.length),
    );
    if (_scroll.hasClients) _scroll.jumpTo(0);
    if (!widget.touch && widget.canControl) _focus.requestFocus();
    _markRead();
  }

  void _changed() {
    if (!mounted) return;
    if (_rooms.roomId != _room) _enter();
    _offer();
    setState(() {});
    _markRead();
  }

  /// The list is reversed, so zero is the newest message.
  void _markRead() {
    if (!_scroll.hasClients || _scroll.offset < 48) _rooms.markRead();
  }

  void _scrolled() {
    _markRead();
    if (_scroll.position.extentAfter < 400) unawaited(_rooms.loadOlder());
  }

  void _draftChanged() {
    final id = _room;
    if (id != null) widget.drafts[id] = _draft.text;
    _dismissed = false;
    setState(_offer);
  }

  void _offer() {
    final place = managementCompletion(_draft.value);
    final before = _offered.elementAtOrNull(_selected)?.id;
    if (_dismissed || place == null || place.command) {
      _offered = const [];
    } else {
      final query = place.query.toLowerCase();
      _offered = [
        for (final target in _rooms.targets)
          if (target.name.toLowerCase().contains(query) ||
              _detail(target).toLowerCase().contains(query))
            target,
      ];
    }
    final kept = _offered.indexWhere((target) => target.id == before);
    _selected = kept < 0 ? 0 : kept;
  }

  String _detail(ManagementRoomTarget target) {
    if (target.bot) return 'Bot';
    final worker = _rooms.worker(target.id);
    return [
      worker?.title ?? '',
      worker?.workspaceName ?? '',
    ].where((part) => part.isNotEmpty).join(' · ');
  }

  void _choose(ManagementRoomTarget target) {
    final place = managementCompletion(_draft.value);
    setState(() {
      _target = target;
      _replyTo = null;
    });
    if (place != null) {
      // The recipient is shown beside the text, not inside it.
      final value = _draft.value;
      final after = value.text.substring(value.selection.baseOffset);
      _draft.value = TextEditingValue(
        text: value.text.substring(0, place.start) + after,
        selection: TextSelection.collapsed(offset: place.start),
      );
    }
    _focus.requestFocus();
  }

  void _reply(ManagementRoomMessage message) {
    final id = message.authorId;
    setState(() {
      _replyTo = message;
      _target = id == null
          ? null
          : (
              bot: message.author == ManagementRoomAuthor.bot,
              id: id,
              name: message.authorName,
            );
    });
    _focus.requestFocus();
  }

  Future<void> _send() async {
    final text = _draft.text.trim();
    if (text.isEmpty || _sending || !widget.canControl) return;
    final room = _room;
    setState(() => _sending = true);
    final sent = await _rooms.post(
      text,
      target: _target,
      replyTo: _replyTo?.id,
    );
    if (!mounted) return;
    if (sent) {
      widget.drafts.remove(room);
      if (_room == room) {
        _draft.clear();
        _target = null;
        _replyTo = null;
        if (_scroll.hasClients) _scroll.jumpTo(0);
      }
    }
    setState(() => _sending = false);
  }

  Future<void> _openWorker(ManagementAssignment item) async {
    final opened = await widget.openWorker!(item);
    if (mounted && !opened) setState(() => _workerGone = true);
  }

  ManagementRoomEntryActions _actions(
    ManagementRoomMessage message,
    bool newest,
  ) {
    final control = widget.canControl && !_rooms.isLobby;
    final worker = _rooms.worker(message.assignmentId);
    final state = worker?.state;
    final target = message.target;
    final chat = target != null && target.bot
        ? _rooms.chatOf(message.projectId, target.id)
        : null;
    final stuck =
        message.problem != null &&
        const {
          ManagementRoomDelivery.queued,
          ManagementRoomDelivery.answering,
          ManagementRoomDelivery.interrupted,
        }.contains(message.delivery);
    final decide = control && widget.canDecide && newest;
    final fromBot = message.author == ManagementRoomAuthor.bot;
    return (
      reply:
          control &&
              (fromBot || newest && _rooms.isReachable(message.assignmentId))
          ? () => _reply(message)
          : null,
      cancel: control && message.delivery == ManagementRoomDelivery.queued
          ? () => unawaited(_rooms.cancel(message))
          : null,
      retry: control && message.delivery == ManagementRoomDelivery.failed
          ? () => unawaited(_rooms.retry(message))
          : null,
      openChat: stuck && chat != null && widget.onOpenChat != null
          ? () => widget.onOpenChat!(chat)
          : null,
      openWorker:
          newest &&
              worker?.tabId != null &&
              state != ManagementAssignmentState.lost &&
              widget.openWorker != null
          ? () => unawaited(_openWorker(worker!))
          : null,
      accept: decide && state == ManagementAssignmentState.reported
          ? () => unawaited(_rooms.accept(worker!))
          : null,
      stop: decide && (state?.active ?? false)
          ? () => unawaited(_rooms.stop(worker!))
          : null,
      openRoom: _rooms.isLobby && widget.onOpenRoom != null
          ? () => widget.onOpenRoom!(message.projectId)
          : null,
    );
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final messages = _rooms.messages;
    // Only the last entry of a worker offers what can be done with it now.
    final newest = <String, String>{
      for (final message in messages)
        if (message.assignmentId case final worker?) worker: message.id,
    };
    final problem = _workerGone
        ? 'The Terminal of this worker is gone.'
        : _rooms.error;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (_rooms.room case final room?) _header(context, room),
        Expanded(
          child: messages.isEmpty
              ? Center(
                  child: Padding(
                    padding: const EdgeInsets.all(24),
                    child: ManagementText(
                      !_rooms.loaded
                          ? 'Loading…'
                          : _rooms.isLobby
                          ? 'Messages from all groups appear here.'
                          : 'Write @ to choose a Bot or a worker. Work they start and finish appears here.',
                      textAlign: TextAlign.center,
                      style: theme.textTheme.bodySmall,
                    ),
                  ),
                )
              : ListView.separated(
                  key: ValueKey('management-room-messages-$_room'),
                  controller: _scroll,
                  reverse: true,
                  padding: const EdgeInsets.all(12),
                  itemCount: messages.length,
                  separatorBuilder: (_, _) => const SizedBox(height: 12),
                  itemBuilder: (context, index) {
                    final message = messages[messages.length - 1 - index];
                    return Align(
                      heightFactor: 1,
                      child: ConstrainedBox(
                        constraints: const BoxConstraints(maxWidth: 760),
                        child: SizedBox(
                          width: double.infinity,
                          child: ManagementRoomEntry(
                            key: ValueKey(message.id),
                            message: message,
                            worker: _rooms.worker(message.assignmentId),
                            answers: _rooms.message(message.replyTo),
                            roomName: _rooms.isLobby
                                ? _rooms.ofProject(message.projectId)?.name
                                : null,
                            actions: _actions(
                              message,
                              newest[message.assignmentId] == message.id,
                            ),
                          ),
                        ),
                      ),
                    );
                  },
                ),
        ),
        if (problem != null)
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
            child: ManagementText(
              problem,
              style: TextStyle(color: theme.colorScheme.error),
            ),
          ),
        if (!_rooms.isLobby && widget.canControl) _composer(context),
      ],
    );
  }

  Widget _header(BuildContext context, ManagementRoom room) {
    final theme = Theme.of(context);
    final bots = _rooms.bots.where((bot) => !bot.archived).toList();
    final lead = bots.where((bot) => bot.id == room.leadBotId).firstOrNull;
    final worktrees = _rooms.worktrees;
    final chosen = _rooms.worktree;
    Widget button(IconData icon, String label) => Padding(
      padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 4),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(icon, size: 14, color: theme.colorScheme.onSurfaceVariant),
          const SizedBox(width: 4),
          Flexible(
            child: Text(
              label,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.bodySmall,
            ),
          ),
        ],
      ),
    );
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 6),
      decoration: BoxDecoration(
        border: Border(
          bottom: BorderSide(color: theme.colorScheme.outlineVariant),
        ),
      ),
      child: Row(
        children: [
          Flexible(
            // The value is wrapped, because a menu ignores a null choice.
            child: PopupMenuButton<(String?,)>(
              key: const Key('management-room-lead'),
              tooltip: managementText(
                context,
                'Gets messages that name nobody',
              ),
              enabled: widget.canControl,
              onSelected: (choice) => unawaited(_rooms.setLead(choice.$1)),
              itemBuilder: (context) => [
                PopupMenuItem(value: (null,), child: ManagementText('Nobody')),
                for (final bot in bots)
                  PopupMenuItem(value: (bot.id,), child: Text(bot.name)),
              ],
              child: button(
                Icons.star_outline,
                managementText(context, 'Lead: {name}', {
                  'name': lead?.name ?? managementText(context, 'Nobody'),
                }),
              ),
            ),
          ),
          if (worktrees.length > 1 || chosen != null)
            Flexible(
              child: PopupMenuButton<(String?,)>(
                key: const Key('management-room-worktree'),
                tooltip: managementText(context, 'Filter by worktree'),
                onSelected: (choice) => _rooms.filter(choice.$1),
                itemBuilder: (context) => [
                  PopupMenuItem(
                    value: (null,),
                    child: ManagementText('All Worktrees'),
                  ),
                  for (final worktree in worktrees.entries)
                    PopupMenuItem(
                      value: (worktree.key,),
                      child: Text(worktree.value),
                    ),
                ],
                child: button(
                  Icons.account_tree_outlined,
                  worktrees[chosen] ?? managementText(context, 'All Worktrees'),
                ),
              ),
            ),
        ],
      ),
    );
  }

  KeyEventResult _key(KeyEvent event) {
    final keyboard = HardwareKeyboard.instance;
    final composing = _draft.value.composing;
    if (widget.touch ||
        event is KeyUpEvent ||
        keyboard.isShiftPressed ||
        keyboard.isControlPressed ||
        keyboard.isAltPressed ||
        keyboard.isMetaPressed ||
        composing.isValid && !composing.isCollapsed) {
      return KeyEventResult.ignored;
    }
    final key = event.logicalKey;
    if (_offered.isNotEmpty) {
      final step = switch (key) {
        LogicalKeyboardKey.arrowUp => -1,
        LogicalKeyboardKey.arrowDown => 1,
        _ => 0,
      };
      if (step != 0) {
        setState(() => _selected = (_selected + step) % _offered.length);
        return KeyEventResult.handled;
      }
      if (key == LogicalKeyboardKey.enter || key == LogicalKeyboardKey.tab) {
        _choose(_offered[_selected]);
        return KeyEventResult.handled;
      }
      if (key == LogicalKeyboardKey.escape) {
        setState(() {
          _dismissed = true;
          _offered = const [];
        });
        return KeyEventResult.handled;
      }
    }
    if (key == LogicalKeyboardKey.escape &&
        (_target != null || _replyTo != null)) {
      setState(() {
        _target = null;
        _replyTo = null;
      });
      return KeyEventResult.handled;
    }
    if (key != LogicalKeyboardKey.enter) return KeyEventResult.ignored;
    if (event is KeyDownEvent) unawaited(_send());
    return KeyEventResult.handled;
  }

  Widget _composer(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final target = _target;
    final lead = _rooms.bots
        .where((bot) => bot.id == _rooms.room?.leadBotId && !bot.archived)
        .firstOrNull;
    final name = target?.name ?? lead?.name;
    return Padding(
      padding: const EdgeInsets.fromLTRB(8, 4, 8, 8),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          if (_offered.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(bottom: 6),
              child: ManagementSuggestionList(
                items: [
                  for (final target in _offered)
                    (
                      insert: target.id,
                      title: target.name,
                      detail: _detail(target),
                    ),
                ],
                selected: _selected,
                touch: widget.touch,
                onChosen: (item) => _choose(
                  _offered.firstWhere((target) => target.id == item.insert),
                ),
              ),
            ),
          Container(
            padding: const EdgeInsets.all(6),
            decoration: BoxDecoration(
              color: colors.secondaryContainer.withValues(alpha: 0.5),
              borderRadius: BorderRadius.circular(14),
              border: Border.all(color: colors.outlineVariant),
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (_replyTo case final message?)
                  Padding(
                    padding: const EdgeInsets.fromLTRB(8, 2, 8, 0),
                    child: Text(
                      '↪ ${message.text.trim().split('\n').first}',
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: theme.textTheme.bodySmall,
                    ),
                  ),
                Focus(
                  canRequestFocus: false,
                  onKeyEvent: (_, event) => _key(event),
                  child: TextField(
                    key: const Key('management-room-input'),
                    controller: _draft,
                    focusNode: _focus,
                    minLines: 1,
                    maxLines: widget.touch ? 6 : 10,
                    style: managementBody(context),
                    decoration: InputDecoration(
                      hintText: managementText(
                        context,
                        'Write a message, @ to choose who gets it',
                      ),
                      filled: false,
                      border: InputBorder.none,
                      enabledBorder: InputBorder.none,
                      focusedBorder: InputBorder.none,
                      contentPadding: const EdgeInsets.fromLTRB(8, 6, 8, 6),
                      isDense: true,
                    ),
                  ),
                ),
                Row(
                  children: [
                    const SizedBox(width: 8),
                    Expanded(
                      child: Text(
                        name == null
                            ? managementText(
                                context,
                                'Note: nobody is asked to act',
                              )
                            : managementText(context, 'To: {name}', {
                                'name': name,
                              }),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: theme.textTheme.bodySmall?.copyWith(
                          color: name == null
                              ? colors.onSurfaceVariant
                              : colors.primary,
                        ),
                      ),
                    ),
                    if (target != null || _replyTo != null)
                      IconButton(
                        tooltip: managementText(context, 'Remove Recipient'),
                        visualDensity: VisualDensity.compact,
                        icon: const Icon(Icons.close, size: 14),
                        onPressed: () => setState(() {
                          _target = null;
                          _replyTo = null;
                        }),
                      ),
                    IconButton(
                      key: const Key('management-room-send'),
                      tooltip: managementText(context, 'Send'),
                      visualDensity: VisualDensity.compact,
                      icon: const Icon(Icons.arrow_upward, size: 18),
                      onPressed: _sending || _draft.text.trim().isEmpty
                          ? null
                          : () => unawaited(_send()),
                    ),
                  ],
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}
