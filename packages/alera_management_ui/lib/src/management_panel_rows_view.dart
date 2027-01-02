part of '../alera_management_ui.dart';

extension _PanelRowsView on _ManagementAgentPanelState {
  Future<ManagementToolDetail?> _toolDetail(
    String id,
    ManagementToolCall tool,
  ) async {
    final detail = await widget.client.toolDetail(
      id,
      tool.generation,
      tool.id!,
    );
    if (detail != null) {
      _toolDetails.remove(tool.key);
      _toolDetails[tool.key] = detail;
      while (_toolDetails.length > 32) {
        _toolDetails.remove(_toolDetails.keys.first);
      }
    }
    return detail;
  }

  // These are display-only projections of live/saved receipts. A malformed
  // item must never replace the entire panel with Flutter's ErrorWidget.
  List<ManagementJson> _reviewRows(Object? value) =>
      managementReviewRows(value);

  Widget _reviewCard(ManagementJson receipt, ManagementScope scope) =>
      buildManagementReviewCard(
        context,
        receipt: receipt,
        scope: scope,
        canDecide: !_busy && _fresh && _canReview,
        onDecide: (scope, turnId, actionId, approve) => unawaited(
          _run(() async {
            await widget.client.decide(scope, turnId, actionId, approve);
          }),
        ),
      );

  Widget _permissionCard(
    ManagementJson permission,
    ManagementScope scope,
    String turn,
  ) => buildManagementPermissionCard(
    permission: permission,
    scope: scope,
    turn: turn,
    enabled: !_busy && _fresh && _canReview,
    touch: _touch,
    onAnswer: (scope, turn, key, option) => unawaited(
      _run(() async {
        await widget.client.permission(scope, turn, key, option);
      }),
    ),
  );

  /// Opening something settled is a request to read it in place.
  void _toggleRow(bool opening, VoidCallback change) {
    if (opening && !_working) _place.setFollowing(false);
    setState(change);
  }

  void _remember(Set<String> open, String key) {
    if (open.length >= 256) open.remove(open.first);
    open.add(key);
  }

  Widget _toolCard(
    String id,
    ManagementMessage message, {
    String? group,
    bool live = false,
  }) => buildManagementToolCard(
    sessionId: id,
    message: message,
    touch: _touch,
    hasDetails: _view['chatVersion'] == 1,
    expandedTools: _expandedTools,
    expandedToolGroups: _expandedToolGroups,
    toolDetails: _toolDetails,
    loadDetail: _toolDetail,
    toggleRow: _toggleRow,
    group: group,
    live: live,
  );

  Widget _toolRun(
    String id,
    List<ManagementMessage> messages, {
    required bool live,
  }) => buildManagementToolRun(
    sessionId: id,
    messages: messages,
    touch: _touch,
    live: live,
    expandedTools: _expandedTools,
    expandedToolGroups: _expandedToolGroups,
    toggleRow: _toggleRow,
    buildMessage: _messageRow,
    buildTool: (message, {group, live = false}) =>
        _toolCard(id, message, group: group, live: live),
  );

  Widget _workerCards(
    ManagementBotWork work,
    Iterable<ManagementAssignment> items,
  ) => buildManagementWorkerCards(
    work: work,
    items: items,
    openReports: _openReports,
    canOpen: widget.platform.openWorker != null,
    canControl: _mayWrite,
    toggleRow: _toggleRow,
    onOpen: (item) =>
        () => unawaited(_openWorker(item)),
    onReply: _replyAbout,
    onStop: (item) {
      if (_canControl) unawaited(_work!.stop(item));
    },
    onHandNow: (item) {
      if (_canControl) unawaited(_work!.handNow(work.botId, item));
    },
  );

  Future<void> _openWorker(ManagementAssignment item) async {
    if (await widget.platform.openWorker!(item) || !mounted) return;
    setState(() => _error = 'The Terminal of this worker is gone.');
  }

  /// The Bot passes it on, so it knows what its worker was told.
  void _replyAbout(ManagementAssignment item) {
    final start = managementText(context, 'About "{title}": ', {
      'title': item.title,
    });
    edit((draft) {
      final text = draft.text.isEmpty ? start : '${draft.text}\n$start';
      return TextEditingValue(
        text: text,
        selection: TextSelection.collapsed(offset: text.length),
      );
    });
  }

  Widget _changedFiles(String id, ManagementTranscriptRow row) =>
      buildManagementChangedFiles(
        sessionId: id,
        row: row,
        messages: _cache!.messages,
        touch: _touch,
        hasDetails: _view['chatVersion'] == 1,
        openChanges: _openChanges,
        toolDetails: _toolDetails,
        loadDetail: _toolDetail,
        toggleRow: _toggleRow,
      );

  Widget _messageRow(
    ManagementMessage message,
    String key, {
    bool endsAnswer = false,
    bool newest = false,
  }) {
    final branches =
        _view['chatVersion'] == 1 && _canSubmitDraft && message.place != null;
    return buildManagementMessageRow(
      context,
      message: message,
      key: key,
      touch: _touch,
      localFiles: !_mobile,
      branches: branches,
      canFork: branches && (widget.platform.openChat != null || !_single),
      canControl: _canControl,
      openThoughts: _openThoughts,
      openPrompts: _openPrompts,
      revealed: _revealed,
      toggleRow: _toggleRow,
      onFork: (target) => unawaited(_run(() => _fork(target))),
      onQuote: _quote,
      onEdit: _startEditing,
      onShowMessage: _showMessage,
      buildActionRow: _actionRow,
      endsAnswer: endsAnswer,
      newest: newest,
    );
  }

  Widget _actionRow(ManagementMessage message, String key) =>
      buildManagementActionRow(
        context,
        message: message,
        key: key,
        fresh: _fresh,
        canReview: _canReview,
        scope: _scope,
        status: _status,
        view: _view,
        touch: _touch,
        openPrompts: _openPrompts,
        toggleRow: _toggleRow,
        buildReviewCard: _reviewCard,
      );

  String _receiptText(ManagementJson receipt) =>
      managementReceiptText(context, receipt);

  Widget? _activity(String id, bool waitingForPerson) =>
      buildManagementActivityLine(
        context,
        sessionId: id,
        sending: _memory.outgoing(id) != null,
        live: _working && _shown,
        phase: _phase,
        waitingForPerson: waitingForPerson,
        messages: _cache?.messages ?? const <ManagementMessage>[],
        touch: _touch,
        openThoughts: _openThoughts,
        toggleRow: _toggleRow,
      );
}
