part of 'management_room_view.dart';

extension _RoomViewEntries on _ManagementRoomViewState {
  /// The work a message asked another computer for, while nobody knows whether
  /// it arrived. The work has the ID of the message.
  ManagementAssignment? _sentTo(ManagementRoomMessage message) =>
      managementIsRemoteProject(message.projectId) &&
          message.delivery == ManagementRoomDelivery.uncertain
      ? _rooms.worker(message.id)
      : null;

  void _openChecks() =>
      unawaited(showManagementCheckSettings(context, rooms: _rooms));

  static bool _mine(ManagementRoomMessage message) =>
      message.author == ManagementRoomAuthor.user;

  /// On the newest card of a work, on one that lists changes, and where a Bot
  /// offers it.
  /// Work on another computer has no worktree here. Its files are asked for.
  VoidCallback? _remoteFiles(ManagementAssignment? work, bool newest) {
    if (work == null ||
        !newest ||
        work.remote?.arrived != true ||
        !widget.canControl ||
        !widget.remoteResults ||
        !_rooms.offers('remoteResults')) {
      return null;
    }
    return () => unawaited(
      showManagementRemoteResults(
        context,
        client: _rooms.client,
        work: work,
        touch: widget.touch,
      ),
    );
  }

  ManagementReviewButtons? _review(ManagementRoomMessage message, bool newest) {
    final open = widget.openReview;
    if (open == null || !_rooms.offers('review')) return null;
    if (!newest && message.changes == null && message.shows == null) {
      return null;
    }
    final target = ManagementReviewTarget.of(
      message,
      _rooms.worker(message.assignmentId),
    );
    return target == null
        ? null
        : ManagementReviewButtons(
            target: target,
            onOpen: open,
            touch: widget.touch,
          );
  }

  ManagementRoomEntryActions _actions(
    ManagementRoomMessage message,
    bool newest,
    bool report,
    bool belowReport,
  ) {
    final control = _mayWrite;
    final worker = _rooms.worker(message.assignmentId);
    final state = worker?.state;
    final told = message.target?.bot == false
        ? _rooms.worker(message.target!.id)
        : null;
    final remote = managementIsRemoteProject(message.projectId);
    // Work on another computer is what a further message is written to.
    final there = remote
        ? _rooms.worker(message.assignmentId ?? message.target?.id)
        : null;
    final further = _rooms.isFurtherRemoteMessage(message);
    // The buttons of the newest card of work between two computers.
    final between = control && newest ? worker : null;
    final peer = widget.otherComputers ? between?.peerControl : null;
    VoidCallback? open(ManagementAssignment? item) => item?.remote != null
        ? () => unawaited(showManagementRemotePlace(context, item!))
        : item?.workerBotId != null
        ? _chatOf(item!.workerBotId!)
        : item?.tabId == null ||
              item!.state == ManagementAssignmentState.lost ||
              widget.openWorker == null
        ? null
        : () => unawaited(_openWorker(item));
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
    final outgoing = _rooms.isOutgoing(message);
    // Nothing can refer to what the Host does not have.
    // Work on another computer takes further messages only while the Host
    // says so, which an older one never does.
    final answers = !control || outgoing
        ? null
        : !remote
        ? _replyTarget(message)
        : there?.remote != null && _rooms.isReachable(there!.id)
        ? (bot: false, id: there.id, name: there.profileName)
        : null;
    final held = message.held;
    final takesBack = control && _takesBack(message);
    return (
      checks: control && message.wakes != null && _rooms.wakesADay != null
          ? _openChecks
          : null,
      undo: control && held ? () => unawaited(_undo(message)) : null,
      // Later it is in the menu only, where nobody presses it by mistake.
      takeBack:
          takesBack &&
              message.isAny(const {
                ManagementRoomDelivery.answering,
                ManagementRoomDelivery.delivered,
              })
          ? () => unawaited(_rooms.takeBack(message))
          : null,
      reply: answers == null ? null : () => _reply(message, answers),
      sendNow:
          control &&
              !held &&
              message.delivery == ManagementRoomDelivery.queued &&
              target != null &&
              !target.bot &&
              // A Bot reads it after what it does now.
              told?.workerBotId == null &&
              // An external Agent reads it when it calls next.
              told?.external == null &&
              told?.activity != ManagementWorkerActivity.waiting
          ? () => unawaited(_rooms.sendNow(message))
          : null,
      cancel: control && message.outbound.state == 'waiting'
          ? () => _rooms.discard(message)
          : control &&
                !held &&
                (message.isAny(const {ManagementRoomDelivery.queued}) ||
                    // Its files are still on their way.
                    further &&
                        message.isAny(const {ManagementRoomDelivery.sending}) &&
                        (there?.remote?.files.any(
                              (file) =>
                                  file.active && file.messageId == message.id,
                            ) ??
                            false))
          ? () => unawaited(_rooms.cancel(message))
          : null,
      retry:
          control &&
              message.outbound.canRetry &&
              (outgoing ||
                  target?.bot != false ||
                  _rooms.isReachable(target?.id))
          ? () => unawaited(_rooms.retry(message))
          : null,
      again: control && message.outbound.state == 'waiting'
          ? () => _editWaiting(message.id)
          : control &&
                !further &&
                message.from == null &&
                _mine(message) &&
                message.delivery == ManagementRoomDelivery.failed &&
                _rooms.peers.isNotEmpty &&
                (_rooms.remoteTask(message.id) != null ||
                    _rooms.worker(message.id)?.remote != null)
          ? () => unawaited(_sendElsewhereAgain(message))
          : null,
      discard: message.outbound.state == 'notAllowed' && outgoing
          ? () => _rooms.discard(message)
          : control &&
                outgoing &&
                message.delivery == ManagementRoomDelivery.failed
          ? () => _rooms.discard(message)
          : null,
      openChat: stuck && chat != null && widget.onOpenChat != null
          ? () => widget.onOpenChat!(chat)
          : null,
      changedFiles: _remoteFiles(worker, newest),
      openWorker: open(worker ?? told ?? message.terminal),
      offersWorker:
          newest || message.terminal != null || _mine(message) && told != null,
      accept:
          control &&
              report &&
              // A report can be there before its work was read.
              worker != null &&
              _rooms.canFinish(worker, decides: widget.canDecide)
          ? () => unawaited(_rooms.finish(worker))
          : null,
      mergeUntil: report ? worker?.mergeUntil : null,
      handNow: control && report && worker?.mergeUntil != null
          ? () => unawaited(_rooms.handNow(worker!))
          : null,
      stop:
          control &&
              newest &&
              worker?.remote?.stopping != true &&
              (widget.canDecide || _rooms.offers('stopWork')) &&
              ((state?.active ?? false) ||
                  (worker?.remote?.hasPendingFiles ?? false))
          ? () => unawaited(_stopWork(worker!))
          : null,
      check: control && !outgoing && remote
          ? _checkOf(newest ? worker : _sentTo(message))
          : null,
      showProject: () => _rooms.open(message.projectId),
      reclaim: between?.remote?.canTakeBack ?? false
          ? () => unawaited(_takeBack(between!))
          : null,
      takeOver: peer?.canTakeOver ?? false
          ? () => unawaited(_takeOver(between!))
          : null,
      handBack: peer?.canHandBack ?? false
          ? () => unawaited(_rooms.handBackPeer(between!))
          : null,
      askLead:
          peer != null &&
              peer.owner != ManagementPeerOwner.hostLead &&
              (peer.canTakeOver || peer.canHandBack)
          ? () => unawaited(_askLeadToJoin(between!))
          : null,
      answer: control ? (choices, own) => _answer(message, choices, own) : null,
      resolveBotCreation: control && message.question?.botCreation != null
          ? (approved) => _rooms.resolveBotCreation(message, approved)
          : null,
      sendToAgent: control && message.question?.agent?.send != null
          ? () => _rooms.sendToAgent(message)
          : null,
      openAskedTerminal: _askedTerminal(message),
      dismiss:
          control &&
              message.question?.botCreation == null &&
              _rooms.canDismiss(message)
          ? (text) => _rooms.dismiss(message, text)
          : null,
      showQuoted: switch (message.replyTo) {
        final id? when _rooms.message(id) != null || _rooms.showsRelations =>
          () => unawaited(_goTo(id)),
        _ => null,
      },
      showAlso: _rooms.showsRelations ? (id) => unawaited(_goTo(id)) : null,
      showReport: switch (_rooms.acceptedReport(message)) {
        final id? when !belowReport => () => unawaited(_openLink(id)),
        _ => null,
      },
      // The Host takes this from the desktop app on this computer only.
      dispatchNow:
          control &&
              newest &&
              !_rooms.client.isRemote &&
              worker != null &&
              worker.external != null &&
              (state == ManagementAssignmentState.preparing ||
                  state == ManagementAssignmentState.running ||
                  state == ManagementAssignmentState.needsInput ||
                  state == ManagementAssignmentState.reported)
          ? () => _rooms.client.dispatchExternalNow(worker.id)
          : null,
      commands: _commandsOf(worker, control && newest),
    );
  }

  /// Read and stopped on this computer only.
  ManagementCommandSource? _commandsOf(
    ManagementAssignment? worker,
    bool shown,
  ) {
    final work = worker?.external;
    if (!shown || _rooms.client.isRemote || worker == null || work == null) {
      return null;
    }
    if (work.commands == 0) return null;
    return (
      count: work.commands,
      running: work.runningCommands,
      load: () => _rooms.client.externalCommands(worker.id),
      stop: _rooms.client.stopExternalCommand,
    );
  }

  Widget _entry(
    ManagementRoomMessage message,
    ManagementRoomMessageLook look, {
    bool inlineCardAnswer = false,
    bool typedAnswer = false,
  }) {
    final actions = _actions(
      message,
      look.newest,
      look.report,
      look.belowReport,
    );
    final folds = managementRoomFolds(message);
    // Whoever looks for it wants to read it.
    if (folds && look.marked) _opened.add(message.id);
    return ManagementRoomMessageMenu(
      text: managementHostWords(context, message.text),
      touch: widget.touch,
      reply: actions.reply,
      showRelations: _rooms.showsRelations && !_rooms.isOutgoing(message)
          ? () => _showRelations(message.id)
          : null,
      takeBack: _mayWrite && _takesBack(message)
          ? () => unawaited(_rooms.takeBack(message))
          : null,
      pinned: _rooms.isPinned(message.id),
      pin: _mayWrite && _rooms.offers('pins') && !_rooms.isOutgoing(message)
          ? () => unawaited(
              _rooms.pin(message.id, pinned: !_rooms.isPinned(message.id)),
            )
          : null,
      builder: (tools) {
        ManagementRoomEntry entry({
          bool folded = false,
          VoidCallback? onFold,
          bool quoteOpen = false,
          VoidCallback? onToggleQuote,
        }) => ManagementRoomEntry(
          message: message,
          tools: tools,
          folded: folded,
          onFold: onFold,
          quoteOpen: quoteOpen,
          onToggleQuote: onToggleQuote,
          toldTitle: switch (message.target) {
            final target? when !target.bot =>
              message.workTitle ?? _rooms.worker(target.id)?.title,
            _ => null,
          },
          worker: _rooms.worker(message.assignmentId),
          sent: _sentTo(message),
          lastReport: look.report,
          accepted: look.accepted,
          takingBack: _rooms.isTakingBack(message.assignmentId ?? ''),
          accepting:
              look.report && _rooms.isAccepting(message.assignmentId ?? ''),
          notAccepted: look.report
              ? _rooms.notAccepted(message.assignmentId ?? '')
              : null,
          answers: _rooms.message(message.replyTo),
          loaded: _rooms.messages,
          choices: switch (message.question) {
            final asked? => widget.memory.roomChoices(
              message.id,
              asked.items.length,
            ),
            _ => null,
          },
          ownAnswers: _rooms.offers('ownAnswers'),
          answerWaits: _rooms.answerWaits(message.id),
          onCancelAnswer: () => _rooms.cancelAnswer(message.id),
          projectName: _rooms.showsAll
              ? _rooms.ofProject(message.projectId)?.name
              : null,
          actions: actions,
          told: look.open ? _rooms.worker(message.target?.id) : null,
          addedTo: _rooms.isFurtherRemoteMessage(message)
              ? _rooms.worker(message.target?.id)
              : null,
          marked: look.marked,
          touch: widget.touch,
          localFiles: widget.localFiles ?? !widget.touch,
          review: _review(message, look.newest),
          onOpenHandedOver: widget.onOpenChat,
          current: look.newest,
          changes: switch (message.changes) {
            final changes? when _rooms.offers('changes') =>
              ManagementRoomChangesCard(
                messageId: message.id,
                changes: changes,
                diffs: _diffs,
                touch: widget.touch,
                load: (file) => _rooms.changeOf(message.id, file),
              ),
            _ => null,
          },
          compactCardAnswer: inlineCardAnswer,
          typedAnswer: typedAnswer,
          answeredAt: switch (message.question?.cardAnswerId) {
            final id? => _rooms.message(id)?.createdAt,
            null => null,
          },
          cardAnswer: switch (message.question) {
            final asked? when asked.cardAnswerId != null => _cardAnswer(asked),
            _ => null,
          },
        );
        if (inlineCardAnswer) return entry();
        return ManagementRoomFold(
          id: message.id,
          opened: _opened,
          builder: (open, toggle) => entry(
            folded: folds && !open,
            onFold: folds ? toggle : null,
            quoteOpen: !folds && open,
            onToggleQuote: folds ? null : toggle,
          ),
        );
      },
    );
  }

  Widget? _cardAnswer(ManagementRoomQuestions asked) {
    final id = asked.cardAnswerId!;
    final answer = _rooms.message(id);
    if (answer == null) return null;
    return KeyedSubtree(
      key: ValueKey('management-room-card-answer-$id'),
      child: _entry(
        answer,
        (
          newest: false,
          report: false,
          open: false,
          marked: false,
          accepted: null,
          belowReport: false,
        ),
        inlineCardAnswer: true,
        typedAnswer:
            asked.own?.any((words) => words?.trim().isNotEmpty ?? false) ??
            false,
      ),
    );
  }
}
