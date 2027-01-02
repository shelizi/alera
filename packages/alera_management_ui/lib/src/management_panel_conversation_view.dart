part of '../alera_management_ui.dart';

extension _PanelConversationView on _ManagementAgentPanelState {
  /// [titled] where nothing else on screen names it.
  Widget _roomView({bool titled = false}) => ManagementRoomView(
    titled: titled,
    controller: _rooms!,
    memory: _memory,
    request: widget.groupRequest,
    canControl: _canControl,
    mayWrite: _mayWrite,
    offline: !widget.connected,
    canDecide: !_mobile,
    // A phone needs full control and a Host that says it takes these.
    otherComputers:
        !_mobile ||
        widget.mobileAccess!['canControl'] == true &&
            widget.mobileAccess!['remoteDispatch'] == true,
    remoteResults: !_mobile || widget.mobileAccess!['remoteResults'] == true,
    touch: _touch,
    localFiles: !_mobile,
    onOpenChat: _select,
    openWorker: widget.platform.openWorker,
    openReview: widget.platform.openReview,
    agentIcon: widget.platform.agentIcon,
    canonicalAgentId: widget.platform.canonicalAgentId,
    agentDisplayName: widget.platform.agentDisplayName,
    agentTypeFilter: widget.platform.agentTypeFilter,
    pickFiles: widget.platform.pickFiles,
    pastedFiles: widget.platform.pastedFiles,
    hasPastedFiles: widget.platform.hasPastedFiles,
    composerBuilder: widget.composerBuilder,
    runCommand: widget.platform.runCommand,
    searchShortcutLabel: widget.platform.roomSearchShortcutLabel,
    onPairComputers: widget.platform.pairComputers,
  );

  /// How a link leads from a chat to a message of the group chat. Null where
  /// there is no group chat to go to.
  ValueChanged<String>? get _openRoomMessage {
    final elsewhere = widget.platform.openRoomMessage;
    if (elsewhere != null) return elsewhere;
    if (_rooms?.supported != true || _single && widget.onChoose == null) {
      return null;
    }
    return (id) {
      _memory.wantMessage(id);
      _openRoom('');
    };
  }

  /// An answer given in a dialog of a chat that follows no group chat would
  /// otherwise wait until one is opened.
  Future<void> _sendWaitingAnswers() async {
    if (_flushing) return;
    _flushing = true;
    await _memory.waitingReady;
    if (mounted &&
        _rooms == null &&
        _peeking == null &&
        widget.connected &&
        _mayWrite &&
        _memory.roomAnswers.isNotEmpty) {
      final rooms =
          ManagementRoomsController(widget.client, const Stream.empty())
            ..keepOutgoing(
              _memory.roomOutgoing,
              answers: _memory.roomAnswers,
              kept: _memory.saveWaiting,
            );
      final notice = await rooms.flushAnswers();
      rooms.dispose();
      if (mounted && notice != null) {
        setState(() => _error = managementText(context, notice));
      }
    }
    _flushing = false;
  }

  /// Shows it above the chat. A phone follows no group chat here, so it reads
  /// the message by itself.
  Future<void> _peekRoomMessage(String id, ValueChanged<String> jump) async {
    final own = _rooms == null
        ? ManagementRoomsController(widget.client, const Stream.empty())
        : null;
    final open = widget.platform.openWorker;
    if (own != null) {
      _peeking = own
        ..keepOutgoing(
          _memory.roomOutgoing,
          answers: _memory.roomAnswers,
          kept: _memory.saveWaiting,
          ready: _memory.waitingReady,
        )
        ..hold(offline: !widget.connected, forbidden: !_mayWrite);
    }
    await showManagementRoomPeek(
      context,
      rooms: _rooms ?? own!,
      memory: _memory,
      messageId: id,
      canControl: _mayWrite,
      canDecide: !_mobile,
      touch: _touch,
      localFiles: !_mobile,
      openWorker: open == null ? null : (item) => unawaited(open(item)),
      onJump: jump,
    );
    if (identical(_peeking, own)) _peeking = null;
    own?.dispose();
    if (own != null && mounted) unawaited(_sendWaitingAnswers());
  }

  Widget _conversation({bool inlineSessionSelector = false}) =>
      ManagementMessageLinks(
        onOpen: switch (_openRoomMessage) {
          final jump? => (id) => unawaited(_peekRoomMessage(id, jump)),
          null => null,
        },
        child: _chat(inlineSessionSelector: inlineSessionSelector),
      );

  Widget _chat({required bool inlineSessionSelector}) {
    final id = _sessionId;
    final record = _record;
    final scope = _scope;
    final cache = _cache;
    if (id == null || record == null || cache == null) {
      return buildManagementEmptyChatState(
        listLoaded: _listLoaded,
        busy: _busy,
        canControl: _canControl,
        onCreate: () => unawaited(_run(() => _create())),
      );
    }
    if (_showReceiptArchive) {
      return buildManagementReceiptArchiveView(
        context,
        sessionId: id,
        selectionEpoch: _selectionEpoch,
        client: widget.client,
        fresh: _fresh,
        canRead: _canRead,
        hasReceiptArchive: _view['receiptArchiveVersion'] == 1,
        onBack: () {
          setState(() {
            _showReceiptArchive = false;
            _place.restoring = true;
          });
          _restoreScroll();
        },
      );
    }
    final pendingPrompt = _memory.pendingPrompt(id);
    final archived = record['archived'] == true;
    final attempted = record['launchAttempted'] == true;
    final native =
        record['nativeSessionId'] is String ||
        record['nativeSessionBound'] == true;
    final recoveryRequired = _view['recoveryRequired'] == true;
    final canResume = _view['canResume'] == true;
    final messages = cache.messages;
    final work = _work?.ofChat(id);
    final workers = {
      for (final item in work?.assignments ?? const <ManagementAssignment>[])
        if (item.chatId == id) item.id: item,
    };
    final historyRows = managementTranscriptRows(
      messages,
      openTurns: _openTurns,
      workers: {...workers.keys},
      live: _working && _shown,
    );
    final sent = _memory.outgoing(id);
    final outgoing = sent != null && !sent.arrivedIn(messages) ? sent : null;
    final actions = _shown && _mayReview
        ? _reviewRows(_status['actions'])
        : <ManagementJson>[];
    final permissions = _shown && _mayReview
        ? _reviewRows(_status['permissions'])
        : <ManagementJson>[];
    final turn = _turn;
    // An action has a line where it happened. Below the newest message are only
    // those that have none, unless the line is just not loaded.
    final told = {for (final message in messages) ?message.actionId};
    final complete = cache.historyLoaded && !cache.hasOlder;
    bool untold(ManagementJson action) =>
        !workers.containsKey(action['actionId']) &&
        !told.contains(action['actionId']) &&
        (complete || turn != null && action['turnId'] == turn);
    final savedReceipts = _shown
        ? _reviewRows(_view['recentActionReceipts'])
              .where(
                (saved) =>
                    untold(saved) &&
                    (saved['taskStatus'] is String ||
                        !actions.any(
                          (live) =>
                              live['actionId'] == saved['actionId'] &&
                              live['status'] == saved['status'],
                        )),
              )
              .toList()
        : <ManagementJson>[];
    final waitingForPerson =
        permissions.any((row) => row['submitted'] != true) ||
        actions.any((row) => row['status'] == 'pendingApproval') ||
        !_mayReview && (_status['pendingApprovals'] as int? ?? 0) > 0;
    final waitingActions = actions.where(
      (row) => row['status'] == 'pendingApproval',
    );
    final permission =
        permissions.where((row) => row['submitted'] != true).firstOrNull ??
        permissions.firstOrNull;
    final permissionCard = scope == null || turn == null || permission == null
        ? null
        : _permissionCard(permission, scope, turn);
    final activity = _activity(id, waitingForPerson);
    final reviewWidgets = <Widget>[
      if (outgoing != null)
        Padding(
          key: ValueKey('management-outgoing-$id'),
          padding: const EdgeInsets.only(
            bottom: ManagementTranscriptRow.stepGap,
          ),
          child: ManagementUserBubble(
            text: managementSplitEditorContext(outgoing.text).words,
            editorContext: managementSplitEditorContext(outgoing.text).context,
            attachments: outgoing.attachments,
            project: outgoing.project?.name,
            touch: _touch,
            localFiles: !_mobile,
            sending: true,
          ),
        ),
      ?activity,
      if (work != null && (work.paused || _work?.error != null))
        ManagementColumn(
          key: ValueKey('management-work-$id'),
          child: Row(
            children: [
              Expanded(
                child: ManagementText(
                  _work?.error ??
                      (work.pausedByUser
                          ? 'The user paused this Bot.'
                          : 'This Bot is paused after several workers failed in a row.'),
                  style: Theme.of(context).textTheme.bodySmall,
                ),
              ),
              if (work.paused)
                TextButton(
                  onPressed: () =>
                      unawaited(_work!.setPaused(work.botId, paused: false)),
                  child: const ManagementText('Resume'),
                ),
            ],
          ),
        ),
      if (scope != null)
        for (final receipt in actions.reversed)
          if (receipt['status'] != 'pendingApproval' && untold(receipt))
            _reviewCard(receipt, scope),
      if (savedReceipts.isNotEmpty)
        ExpansionTile(
          key: ValueKey('management-receipts-$id'),
          title: ManagementText(
            'Saved action receipts ({count})',
            values: {'count': savedReceipts.length},
          ),
          children: [
            for (final receipt in savedReceipts)
              if (receipt['actionId'] is! String ||
                  receipt['status'] is! String)
                managementInvalidReviewCard()
              else
                ListTile(
                  dense: true,
                  title: Text(
                    "${managementText(context, receipt['actionKind']?.toString() ?? '')} · ${managementText(context, receipt['status']?.toString() ?? '')}",
                  ),
                  subtitle: SelectableText(_receiptText(receipt)),
                  trailing: receipt['verifyBeforeRetry'] == true
                      ? const Icon(Icons.warning_amber, size: 18)
                      : null,
                ),
          ],
        ),
    ];
    final earlier = cache.hasOlder;
    // Keep row state associated with event identity when earlier pages shift
    // the list. Group headers use their first member's identity.
    String historyKey(int row) => 'history-$id-${historyRows[row].key}';

    final historyIndices = <String, int>{
      for (var i = 0; i < historyRows.length; i++) historyKey(i): i,
    };
    // Keep the first retained row of the initial page at logical offset zero.
    // Older pages extend before it; Flutter retains the current pixel offset
    // without estimating the heights of unseen preceding messages.
    final origin = _memory.historyOrigin(id);
    // A folded turn may have no row for it, so the next one stands in.
    final originAt = origin == null
        ? -1
        : messages.indexWhere((message) => message.key == origin);
    var split = originAt < 0
        ? -1
        : historyRows.indexWhere((row) => row.end > originAt);
    if (split < 0) {
      split = 0;
      if (messages.isNotEmpty && messages.first.key != null) {
        _memory.saveHistoryOrigin(id, messages.first.key!);
      }
    }
    final olderCount = split + (earlier ? 1 : 0);
    _rows = historyRows;
    _place.rowKeys = [
      for (var i = 0; i < historyRows.length; i++) historyKey(i),
    ];
    final matches = _finder.isOpen
        ? managementFindMatches(messages, _finder.text.text)
        : const <String>[];
    final tasks = managementTasks(_status['plan']);
    final rail = [
      for (final message in messages)
        if (message.kind == 'user' && message.key != null)
          (
            key: message.key!,
            text: message.text.isNotEmpty
                ? managementOwnAnswerWords(context, message.text)
                : message.attachments.map((item) => item.name).join(', '),
          ),
    ];

    final newest = historyRows.lastIndexWhere((row) => row.endsAnswer);
    final unreadAt = _unreadFrom == null
        ? -1
        : messages.indexWhere((message) => message.key == _unreadFrom);
    Widget historyRow(BuildContext context, int index) {
      if (index < historyRows.length) {
        final row = historyRows[index];
        final child = switch (row.kind) {
          ManagementRowKind.turn => ManagementTurnBar(
            state: row.state,
            elapsed: row.elapsed,
            startedAt: row.state == ManagementTurnState.running
                ? _turnStarted?.at
                : null,
            touch: _touch,
            open: row.hasWork ? row.open : null,
            onTap: row.hasWork
                ? () => _toggleRow(!row.open, () {
                    row.open
                        ? _openTurns.remove(row.key)
                        : _remember(_openTurns, row.key);
                  })
                : null,
          ),
          ManagementRowKind.tools when row.end - row.start > 1 => _toolRun(
            id,
            messages.sublist(row.start, row.end),
            live: row.live,
          ),
          ManagementRowKind.tools => _toolCard(
            id,
            messages[row.start],
            live: row.live,
          ),
          ManagementRowKind.changes => _changedFiles(id, row),
          ManagementRowKind.workers => _workerCards(
            work!,
            messages
                .getRange(row.start, row.end)
                .map((message) => workers[message.actionId])
                .nonNulls,
          ),
          ManagementRowKind.routine => ManagementReminderLine(
            reminder: messages[row.start].reminder,
            quiet: true,
            elapsed: row.elapsed,
            touch: _touch,
            open: row.open,
            onTap: () => _toggleRow(!row.open, () {
              row.open
                  ? _openTurns.remove(row.key)
                  : _remember(_openTurns, row.key);
            }),
          ),
          ManagementRowKind.routines => ManagementRoutinesLine(
            count: row.members.length,
            latest: messages
                .getRange(row.start, row.end)
                .map((message) => message.reminder?.at)
                .nonNulls
                .lastOrNull,
            touch: _touch,
            open: row.open,
            onTap: () => _toggleRow(!row.open, () {
              row.open
                  ? _openTurns.removeAll(row.members)
                  : _remember(_openTurns, row.key);
            }),
          ),
          ManagementRowKind.reminder => Padding(
            padding: const EdgeInsets.only(left: 20),
            child: SelectableText(
              messages[row.start].text,
              style: Theme.of(context).textTheme.bodySmall,
            ),
          ),
          ManagementRowKind.message =>
            index == historyRows.length - 1 &&
                    row.end == messages.length &&
                    messages[row.start].kind == 'assistant' &&
                    messages[row.start].key != null
                ? ValueListenableBuilder<int>(
                    valueListenable: _tailVersion,
                    builder: (_, _, _) {
                      final base = messages[row.start];
                      final live =
                          _tailSessionId == id && _tailMessage?.key == base.key
                          ? _tailMessage!
                          : base;
                      return _messageRow(
                        live,
                        historyKey(index),
                        endsAnswer: row.endsAnswer,
                        newest: index == newest,
                      );
                    },
                  )
                : _messageRow(
                    messages[row.start],
                    historyKey(index),
                    endsAnswer: row.endsAnswer,
                    newest: index == newest,
                  ),
        };
        final column = ManagementColumn(
          key: ValueKey(historyKey(index)),
          child: Padding(
            padding: EdgeInsets.only(
              bottom:
                  index == historyRows.length - 1 &&
                      activity != null &&
                      outgoing == null
                  ? ManagementTranscriptRow.stepGap
                  : row.gap,
            ),
            child: ManagementRowAnchor(
              id: historyKey(index),
              anchors: _place.anchors,
              marked:
                  _finder.current != null &&
                  row.kind != ManagementRowKind.turn &&
                  row.kind != ManagementRowKind.changes &&
                  row.kind != ManagementRowKind.workers &&
                  messages
                      .getRange(row.start, row.end)
                      .any((message) => message.key == _finder.current),
              child: child,
            ),
          ),
        );
        if (unreadAt < row.start || unreadAt >= row.end) return column;
        return Column(
          key: column.key,
          children: [
            const ManagementColumn(
              child: ManagementUnreadLine(key: Key('management-chat-unread')),
            ),
            ManagementColumn(child: column.child),
          ],
        );
      }
      index -= historyRows.length;
      return ManagementColumn(
        key: reviewWidgets[index].key,
        child: reviewWidgets[index],
      );
    }

    final tray = buildManagementChatTray(
      tasks: tasks,
      tasksOpen: _tasksOpen,
      onToggleTasks: () => setState(() => _tasksOpen = !_tasksOpen),
      status: _status,
      queue: _memory.queue(id),
      draft: _draft,
      draftEmpty:
          _draft.text.isEmpty &&
          _attached.isEmpty &&
          _memory.project(id) == null,
      touch: _touch,
      queueOpen: _queueOpen,
      onToggleQueue: () => setState(() => _queueOpen = !_queueOpen),
      canSendNow: _canSendNow,
      onSendNow: (index) => _sendNow(id, index),
      onEditQueued: (index) => setState(() {
        _setDraft(id, _memory.queue(id).removeAt(index));
        _draftFocus.requestFocus();
      }),
      onDeleteQueued: (index) => setState(() {
        widget.platform.editorContext?.forget(id);
        _memory.queue(id).removeAt(index);
      }),
      onClearQueue: () => setState(() {
        widget.platform.editorContext?.forget(id);
        _memory.queue(id).clear();
      }),
      canResume: _canSubmitDraft,
      onResumeQueue: () => _resumeQueue(id),
    );
    // Something that cannot be read is no reason to take the composer away.
    final asks = permissionCard is ManagementPermissionCard;
    final reviewIndices = <Key, int>{
      for (var i = 0; i < reviewWidgets.length; i++)
        if (reviewWidgets[i].key case final key?)
          key: historyRows.length - split + i,
    };
    final statusControls = buildManagementChatStatusControls(
      context,
      record: record,
      status: _status,
      inlineSessionSelector: inlineSessionSelector,
      quiet: _single || _sheet,
      touch: _touch,
      compactIconStyle: _compactIconStyle,
      fresh: _fresh,
      settling: _settling,
      archived: archived,
      recoveryRequired: recoveryRequired,
      attempted: attempted,
      canResume: canResume,
      configPending: _configPending,
      busy: _busy,
      canControl: _canControl,
      listed: _listed,
      phase: _phase,
      phaseLabel: _phaseLabel(_phase),
      onRetry: () => unawaited(
        _run(() async {
          await widget.client.start(id);
        }),
      ),
      sessionMenu: () => _sessionMenu(_record),
    );
    return Focus(
      focusNode: _chatFocus,
      canRequestFocus: !_touch,
      onKeyEvent: (_, event) {
        final keyboard = HardwareKeyboard.instance;
        final command = defaultTargetPlatform == TargetPlatform.macOS
            ? keyboard.isMetaPressed
            : keyboard.isControlPressed;
        if (event is! KeyDownEvent ||
            event.logicalKey != LogicalKeyboardKey.keyF ||
            !command ||
            keyboard.isShiftPressed ||
            keyboard.isAltPressed) {
          return KeyEventResult.ignored;
        }
        _finder.open();
        return KeyEventResult.handled;
      },
      child: Listener(
        onPointerDown: _touch ? null : (_) => _keepChatFocus(),
        child: LayoutBuilder(
          builder: (context, pane) => Column(
            children: [
              if (inlineSessionSelector)
                _sessionSelector(status: statusControls)
              else if (!_single)
                Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 8),
                  child: statusControls,
                ),
              ...buildManagementChatBanners(
                context,
                record: record,
                status: _status,
                cache: cache,
                pendingPrompt: pendingPrompt,
                single: _single,
                mobile: _mobile,
                canReview: _canReview,
                canControl: _canControl,
                fresh: _fresh,
                active: _active,
                busy: _busy,
                archived: archived,
                native: native,
                attempted: attempted,
                canResume: canResume,
                recoveryRequired: recoveryRequired,
                phase: _phase,
                onDismissUnknownPrompt: () =>
                    setState(() => _memory.acknowledgeUnknownPrompt(id)),
                onRetrySave: () => unawaited(
                  _run(() async {
                    await widget.client.flushHistory(id);
                  }),
                ),
              ),
              if (!_single) const Divider(height: 1),
              Expanded(
                child: ManagementTranscriptView(
                  scroll: _place,
                  id: id,
                  top: _single ? 48 : 16,
                  bottom: _single ? 32 : 24,
                  hasOlder: olderCount > 0,
                  leading: earlier ? 1 : 0,
                  dismissesKeyboard: _touch,
                  fades: true,
                  rail: rail,
                  onRail: _showMessage,
                  stampOf: (key) {
                    final at = _place.rowKeys.indexOf(key);
                    if (at < 0 || at >= historyRows.length) return null;
                    final row = historyRows[at];
                    return managementChatStamp(
                      messages.getRange(row.start, row.end),
                    );
                  },
                  onUserScroll: () => _forceFollow = false,
                  news: () => _leftAt != null && messages.last.key != _leftAt,
                  onNearStart: () {
                    if (!earlier || _loadingOlder || _refreshing || _busy) {
                      return;
                    }
                    WidgetsBinding.instance.addPostFrameCallback((_) {
                      if (mounted && _sessionId == id) unawaited(_loadOlder());
                    });
                  },
                  behind:
                      messages.isEmpty &&
                          reviewWidgets.isEmpty &&
                          (_historyCaughtUp || !_canRead)
                      ? ManagementEmptyChat(
                          identity: _single ? widget.platform.identity : null,
                        )
                      : null,
                  older: SliverChildBuilderDelegate(
                    (context, index) {
                      if (index < split) {
                        return historyRow(context, split - 1 - index);
                      }
                      return TextButton(
                        key: ValueKey('management-history-older-$id'),
                        onPressed: _loadingOlder || _busy
                            ? null
                            : () => unawaited(_loadOlder()),
                        child: ManagementText(
                          _loadingOlder
                              ? 'Loading earlier messages…'
                              : 'Load earlier messages',
                        ),
                      );
                    },
                    childCount: olderCount,
                    findChildIndexCallback: (key) {
                      if (key == ValueKey('management-history-older-$id')) {
                        return earlier ? split : null;
                      }
                      final index = key is ValueKey<String>
                          ? historyIndices[key.value]
                          : null;
                      return index != null && index < split
                          ? split - 1 - index
                          : null;
                    },
                  ),
                  newer: SliverChildBuilderDelegate(
                    (context, index) => historyRow(context, split + index),
                    childCount:
                        historyRows.length - split + reviewWidgets.length,
                    findChildIndexCallback: (key) {
                      final index = key is ValueKey<String>
                          ? historyIndices[key.value]
                          : null;
                      return index != null && index >= split
                          ? index - split
                          : reviewIndices[key];
                    },
                  ),
                  children: [
                    if (_single) ...[
                      if (widget.platform.identity case final identity?
                          when identity.home)
                        Positioned(
                          top: 8,
                          left: 72,
                          right: 72,
                          child: Center(
                            child: ManagementChatPill(identity: identity),
                          ),
                        ),
                      Positioned(
                        top: 8,
                        right: 8,
                        child: DecoratedBox(
                          // Messages pass below it.
                          decoration: BoxDecoration(
                            color: Theme.of(context).colorScheme.surface,
                            borderRadius: BorderRadius.circular(20),
                          ),
                          child: statusControls,
                        ),
                      ),
                    ],
                    if (_finder.isOpen)
                      Positioned(
                        right: _single ? 48 : 12,
                        top: 8,
                        child: ManagementFindBar(
                          controller: _finder.text,
                          focusNode: _finder.focus,
                          count: matches.length,
                          current: _finder.current == null
                              ? null
                              : matches
                                    .indexOf(_finder.current!)
                                    .clamp(0, matches.length),
                          loading:
                              _finder.readingEarlier &&
                              _finder.text.text.trim().isNotEmpty,
                          onStep: _finder.step,
                          onClose: () {
                            _finder.close();
                            if (!_touch) _draftFocus.requestFocus();
                          },
                        ),
                      ),
                  ],
                ),
              ),
              if (scope != null && waitingActions.isNotEmpty)
                ConstrainedBox(
                  constraints: BoxConstraints(maxHeight: pane.maxHeight / 2),
                  child: SingleChildScrollView(
                    primary: false,
                    padding: const EdgeInsets.fromLTRB(12, 4, 12, 0),
                    child: ManagementColumn(
                      child: Column(
                        children: [
                          for (final receipt in waitingActions)
                            _reviewCard(receipt, scope),
                        ],
                      ),
                    ),
                  ),
                ),
              if (permissionCard != null && !asks)
                Padding(
                  padding: const EdgeInsets.fromLTRB(12, 4, 12, 0),
                  child: ManagementColumn(child: permissionCard),
                ),
              ListenableBuilder(
                listenable: Listenable.merge([_suggestions, _draftFocus]),
                builder: (context, _) =>
                    _suggestions.items.isEmpty ||
                        (!_draftFocus.hasFocus && !_touch)
                    ? const SizedBox.shrink()
                    : Padding(
                        padding: const EdgeInsets.fromLTRB(12, 4, 12, 0),
                        child: ManagementColumn(
                          child: TextFieldTapRegion(
                            child: ManagementSuggestionList(
                              items: _suggestions.items,
                              selected: _suggestions.selected,
                              onChosen: _choose,
                              touch: _touch,
                            ),
                          ),
                        ),
                      ),
              ),
              if (tray.isNotEmpty)
                Padding(
                  padding: const EdgeInsets.fromLTRB(12, 4, 12, 0),
                  child: ManagementColumn(
                    child: ManagementTray(sections: tray),
                  ),
                ),
              if (asks)
                ConstrainedBox(
                  constraints: BoxConstraints(maxHeight: pane.maxHeight * 0.6),
                  child: Padding(
                    padding: EdgeInsets.fromLTRB(
                      12,
                      tray.isEmpty ? 4 : 0,
                      12,
                      12,
                    ),
                    child: ManagementColumn(child: permissionCard),
                  ),
                )
              else
                Padding(
                  padding: EdgeInsets.fromLTRB(
                    12,
                    tray.isEmpty ? 4 : 0,
                    12,
                    12,
                  ),
                  child: ManagementColumn(
                    child: _composer(
                      withManagementEditorContextBar(
                        widget.platform.editorContext,
                        buildManagementComposerBox(
                          context,
                          editing: _editing != null,
                          busy: _busy,
                          onCancelEdit: _stopEditing,
                          attached: _attached,
                          localFiles: !_mobile,
                          picturesAsLinks: _status['imagesSupported'] == false,
                          onRemoveAttachment: (item) => setState(
                            () => _memory.saveAttachments(id, [
                              for (final kept in _attached)
                                if (!identical(kept, item)) kept,
                            ]),
                          ),
                          draftField: _draftField(id, archived),
                          configPending: _configPending,
                          configChangeError:
                              _status['configChangeError'] as String?,
                          offline: _mayWrite && !widget.connected,
                          footer: _composerFooter(scope, archived),
                        ),
                      ),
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
