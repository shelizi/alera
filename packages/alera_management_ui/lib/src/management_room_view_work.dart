// An extension of the State calls setState for it.
// ignore_for_file: invalid_use_of_protected_member

part of 'management_room_view.dart';

extension _RoomViewWork on _ManagementRoomViewState {
  /// Ends the answer of a Bot, where the Host can do it.
  VoidCallback? _stopOf(String bot) =>
      widget.canControl && _rooms.offers('stopAnswer')
      ? () => unawaited(_rooms.stopAnswer(bot))
      : null;

  /// What the send button does while the lead writes and nothing else is
  /// written.
  VoidCallback? get _stopLead {
    final lead = _rooms.lead;
    return lead != null && lead.works && _leadAnswers && _empty
        ? _stopOf(lead.id)
        : null;
  }

  /// Leads to the chat a Bot answers the group chat in.
  VoidCallback? _chatOf(String bot) => switch (_rooms.chatOf('', bot)) {
    final chat? when widget.onOpenChat != null => () => widget.onOpenChat!(
      chat,
    ),
    _ => null,
  };

  /// Everyone who works on something, the lead first.
  List<ManagementRoomWork> _busy(List<ManagementRoomMessage> messages) {
    final lead = _rooms.lead;
    final bots = <String, (String, String)>{
      if (lead != null && lead.works) lead.id: (lead.name, ''),
      for (final message in messages)
        for (final sent in message.sent)
          if (sent.delivery == ManagementRoomDelivery.answering &&
              sent.problem == null &&
              sent.target.bot)
            sent.target.id: (
              sent.target.name,
              managementSaidStart(message.text),
            ),
    };
    // Named by the Host among those that wait.
    final asking = {for (final bot in _rooms.waiting) bot.botId};
    return [
      for (final MapEntry(key: id, value: (name, title)) in bots.entries)
        if (!asking.contains(id))
          ManagementRoomWork.bot(
            name: name,
            title: title,
            asks: lead?.id == id ? lead?.approval?.title : null,
            cache: lead?.id == id ? lead?.cache : null,
            actions: (
              stop: _stopOf(id),
              close: null,
              reopen: null,
              check: null,
              open: _chatOf(id),
            ),
          ),
      for (final worker in _rooms.workers)
        if (worker.handedOverTo == null &&
            (worker.activity == ManagementWorkerActivity.working ||
                worker.activity == ManagementWorkerActivity.waiting ||
                worker.approval != null ||
                worker.quotaPause != null))
          _work(worker),
    ];
  }

  Future<bool> _answer(
    ManagementRoomMessage message,
    List<List<int>> choices,
    List<String?> own,
  ) async {
    final sent = await _rooms.answer(message, choices, own);
    if (sent) widget.memory.forgetRoomChoices(message.id);
    return sent;
  }

  VoidCallback? _askedTerminal(ManagementRoomMessage message) =>
      switch (message.question?.agent) {
        final agent? when widget.openWorker != null => () => unawaited(
          _openWorker(agent.terminal),
        ),
        _ => null,
      };

  /// A question that is settled, to look back at. It takes no press.
  Widget? _settledCard(String id) {
    final message = _rooms.message(id);
    final asked = message?.question;
    if (message == null || asked == null) return null;
    return ManagementRoomQuestionCard(
      asked: asked,
      choices: widget.memory.roomChoices(message.id, asked.items.length),
      touch: widget.touch,
      onOpenTerminal: _askedTerminal(message),
    );
  }

  /// What Bots and Agents asked. The card in the list has the same choices as
  /// the one in the chat.
  List<ManagementRoomWaitingQuestion> _questions() => [
    for (final message in _rooms.questions)
      (
        message: message,
        place: _place(
          message.projectId,
          _rooms.worker(message.assignmentId)?.workspaceName ?? '',
        ),
        open: () => unawaited(_goTo(message.id)),
        card: _mayWrite
            ? (context) => ManagementRoomQuestionCard(
                key: ValueKey('management-waiting-card-${message.id}'),
                asked: message.question!,
                choices: widget.memory.roomChoices(
                  message.id,
                  message.question!.items.length,
                ),
                ownAnswers: _rooms.offers('ownAnswers'),
                touch: widget.touch,
                waiting: _rooms.answerWaits(message.id),
                onCancelWaiting: () => _rooms.cancelAnswer(message.id),
                onAnswer: (choices, own) => _answer(message, choices, own),
                onResolveBotCreation: message.question!.botCreation == null
                    ? null
                    : (approved) =>
                          _rooms.resolveBotCreation(message, approved),
                onSendToAgent: message.question!.agent?.send == null
                    ? null
                    : () => _rooms.sendToAgent(message),
                onOpenTerminal: _askedTerminal(message),
                onDismiss:
                    message.question!.botCreation == null &&
                        _rooms.canDismiss(message)
                    ? (text) => _rooms.dismiss(message, text)
                    : null,
              )
            : null,
      ),
  ];

  List<ManagementRoomWaitingApproval> _approvals() => [
    for (final bot in _rooms.waiting)
      (
        bot: bot,
        open: widget.onOpenChat == null
            ? null
            : () => widget.onOpenChat!(bot.chatId),
      ),
  ];

  /// Finished work that somebody still checks. Each leads to its card.
  List<ManagementRoomReport> _reports() => [
    for (final item in _rooms.reported)
      if (_rooms.reportOf(item) case final message?)
        (
          item: item,
          place: _place(item.projectId, item.workspaceName),
          open: () => unawaited(_goTo(message)),
        ),
  ];

  /// Running Agents that are not in the chat yet for the current filter.
  List<ManagementRoomAgent> _otherRunning() {
    if (!_rooms.offers('followAgents')) return const [];
    final project = _rooms.showsAll ? null : _rooms.project;
    final worktree = _rooms.worktree;
    return [
      for (final agent
          in _rooms.openAgents.items ?? const <ManagementRoomAgent>[])
        if (!agent.inChat &&
            !agent.closed &&
            (agent.state == ManagementWorkerActivity.working ||
                agent.state == ManagementWorkerActivity.waiting) &&
            (project == null || agent.projectId == project) &&
            (worktree == null || agent.workspaceId == worktree))
          agent,
    ];
  }

  /// A worker with what can be done with it, in the list and on the board.
  ManagementRoomWork _work(ManagementAssignment item) {
    final decide = _mayWrite && widget.canDecide && !_rooms.isChanging(item.id);
    final handover = item.handedOverTo;
    final replacement = handover == null
        ? null
        : _rooms.worker(handover.assignmentId);
    final openHandover = replacement == null
        ? null
        : replacement.remote != null
        ? () => unawaited(showManagementRemotePlace(context, replacement))
        : replacement.workerBotId != null
        ? _chatOf(replacement.workerBotId!)
        : replacement.tabId == null ||
              replacement.canReopen ||
              replacement.state == ManagementAssignmentState.lost ||
              widget.openWorker == null
        ? null
        : () => unawaited(_openWorker(replacement));
    return ManagementRoomWork.worker(
      item,
      (
        // A Bot has no Terminal to close, so its work can be stopped here.
        stop:
            (item.workerBotId != null || item.remote?.stopping == false) &&
                item.state.active &&
                _mayWrite &&
                (widget.canDecide || _rooms.offers('stopWork'))
            ? () => unawaited(_stopWork(item))
            : null,
        close: decide && item.canClose && _rooms.offers('close')
            ? () => unawaited(_closeWorker(item))
            : null,
        reopen: decide && item.canReopen && _rooms.offers('reopen')
            ? () => unawaited(_rooms.reopen(item))
            : null,
        check: _checkOf(item),
        open: item.remote != null
            ? () => unawaited(showManagementRemotePlace(context, item))
            : item.workerBotId != null
            ? _chatOf(item.workerBotId!)
            : item.tabId == null ||
                  item.canReopen ||
                  item.state == ManagementAssignmentState.lost ||
                  widget.openWorker == null
            ? null
            : () => unawaited(_openWorker(item)),
      ),
      place: _place(item.projectId, item.workspaceName),
      onOpenHandover: openHandover,
    );
  }

  Future<void> _openWorker(ManagementAssignment item) async {
    final opened = await widget.openWorker!(item);
    if (mounted) setState(() => _workerGone = !opened);
  }

  /// Whoever went on to something else keeps the button instead.
  void _openAskedTerminal() {
    if (_sentHere.isEmpty || widget.openWorker == null) return;
    // Messages joined while they waited are answered under another ID.
    List<String> written(ManagementRoomMessage message) =>
        switch (message.replyTo) {
          final id? => _rooms.writtenAs(id),
          null => const [],
        };
    final asked = _rooms.messages.reversed
        .where(
          (message) =>
              message.terminal != null &&
              written(message).any(_sentHere.contains),
        )
        .firstOrNull;
    if (asked == null) return;
    _sentHere.removeAll(written(asked));
    final state = WidgetsBinding.instance.lifecycleState;
    if (_draft.text.trim().isEmpty &&
        _files.items.isEmpty &&
        _panel == null &&
        (widget.touch || _focus.hasFocus) &&
        (state == null || state == AppLifecycleState.resumed) &&
        (ModalRoute.of(context)?.isCurrent ?? true)) {
      unawaited(_openWorker(asked.terminal!));
    }
  }
}
