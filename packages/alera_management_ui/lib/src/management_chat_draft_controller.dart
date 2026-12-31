import 'dart:async';
import 'dart:convert';

import 'package:alera_management/alera_management.dart';
import 'package:alera_shared/chat_card_words.dart';
import 'package:flutter/material.dart';
import 'package:uuid/uuid.dart';

import 'management_editor_context_card.dart';
import 'management_host_reason.dart';
import 'management_next_message.dart';
import 'management_recall.dart';
import 'management_suggestions.dart';

typedef ManagementEditingState = ({
  ManagementMessage message,
  ManagementDraftMessage aside,
});

/// Owns draft mutations, queued follow-ups, editing, forking, hand-over,
/// recall, suggestions, and message delivery for one chat panel.
final class ManagementChatDraftController {
  ManagementChatDraftController({
    required ManagementAgentClient Function() client,
    required ManagementSessionMemory Function() memory,
    required this.draft,
    required this.draftFocus,
    required this.suggestions,
    required this.recall,
    required bool Function() mounted,
    required bool Function() disposed,
    required bool Function() touch,
    required bool Function() canControl,
    required bool Function() busy,
    required bool Function() fresh,
    required bool Function() settling,
    required bool Function() configPending,
    required bool Function() historyCaughtUp,
    required bool Function() working,
    required String Function() phase,
    required String? Function() sessionId,
    required String? Function() generation,
    required String? Function() turn,
    required int Function() selectionEpoch,
    required ManagementScope? Function() scope,
    required ManagementJson Function() status,
    required ManagementJson Function() view,
    required ManagementJson? Function() record,
    required ManagementSessionCache? Function() cache,
    required bool Function(String id, int epoch) isCurrent,
    required Future<List<ManagementSuggestion>?> Function(
      String sessionId,
      String query,
    )?
    findFiles,
    ManagementEditorContextSource? Function()? editorContext,
    required Future<void> Function(Future<void> Function() action) run,
    required Future<void> Function() refresh,
    required void Function(String id) syncDraft,
    required void Function() forgetTranscript,
    required void Function(String id, int epoch) scrollToLatest,
    required void Function() markForceFollow,
    required void Function() resetPlaceForFollow,
    required void Function(bool fresh) applyLiveView,
    required void Function(String message) onError,
    required void Function() onListDirty,
    required void Function(String target, String title) onForkOpened,
    required String? Function() preparedId,
    required void Function(String? value) setPreparedId,
    required Future<String?>? Function() preparing,
    required void Function(Future<String?>? value) setPreparing,
    required void Function(VoidCallback fn) setState,
  }) : _client = client,
       _memory = memory,
       _mounted = mounted,
       _disposed = disposed,
       _touch = touch,
       _canControl = canControl,
       _busy = busy,
       _fresh = fresh,
       _settling = settling,
       _configPending = configPending,
       _historyCaughtUp = historyCaughtUp,
       _working = working,
       _phase = phase,
       _sessionId = sessionId,
       _generation = generation,
       _turn = turn,
       _selectionEpoch = selectionEpoch,
       _scope = scope,
       _status = status,
       _view = view,
       _record = record,
       _cache = cache,
       _isCurrent = isCurrent,
       _findFiles = findFiles,
       _editorContext = editorContext,
       _run = run,
       _refresh = refresh,
       _syncDraft = syncDraft,
       _forgetTranscript = forgetTranscript,
       _scrollToLatest = scrollToLatest,
       _markForceFollow = markForceFollow,
       _resetPlaceForFollow = resetPlaceForFollow,
       _applyLiveView = applyLiveView,
       _onError = onError,
       _onListDirty = onListDirty,
       _onForkOpened = onForkOpened,
       _preparedId = preparedId,
       _setPreparedId = setPreparedId,
       _preparing = preparing,
       _setPreparing = setPreparing,
       _setState = setState;

  final ManagementAgentClient Function() _client;
  final ManagementEditorContextSource? Function()? _editorContext;
  final ManagementSessionMemory Function() _memory;
  final TextEditingController draft;
  final FocusNode draftFocus;
  final ManagementSuggestionModel suggestions;
  final ManagementRecall recall;
  final bool Function() _mounted;
  final bool Function() _disposed;
  final bool Function() _touch;
  final bool Function() _canControl;
  final bool Function() _busy;
  final bool Function() _fresh;
  final bool Function() _settling;
  final bool Function() _configPending;
  final bool Function() _historyCaughtUp;
  final bool Function() _working;
  final String Function() _phase;
  final String? Function() _sessionId;
  final String? Function() _generation;
  final String? Function() _turn;
  final int Function() _selectionEpoch;
  final ManagementScope? Function() _scope;
  final ManagementJson Function() _status;
  final ManagementJson Function() _view;
  final ManagementJson? Function() _record;
  final ManagementSessionCache? Function() _cache;
  final bool Function(String id, int epoch) _isCurrent;
  final Future<List<ManagementSuggestion>?> Function(
    String sessionId,
    String query,
  )?
  _findFiles;
  final Future<void> Function(Future<void> Function() action) _run;
  final Future<void> Function() _refresh;
  final void Function(String id) _syncDraft;
  final void Function() _forgetTranscript;
  final void Function(String id, int epoch) _scrollToLatest;
  final void Function() _markForceFollow;
  final void Function() _resetPlaceForFollow;
  final void Function(bool fresh) _applyLiveView;
  final void Function(String message) _onError;
  final void Function() _onListDirty;
  final void Function(String target, String title) _onForkOpened;
  final String? Function() _preparedId;
  final void Function(String? value) _setPreparedId;
  final Future<String?>? Function() _preparing;
  final void Function(Future<String?>? value) _setPreparing;
  final void Function(VoidCallback fn) _setState;

  ManagementEditingState? editing;
  List<ManagementProjectRef> projects = const [];
  bool namesProject = false;
  bool _handingOver = false;
  Set<String>? knownAnswers;
  ({String turn, DateTime at})? turnStarted;

  List<ManagementAttachment> get attached {
    final id = _sessionId();
    return id == null ? const [] : _memory().attachments(id);
  }

  /// A phone is not told where files of the computer are, so it cannot send
  /// those again.
  static ManagementDraftMessage again(ManagementMessage message) =>
      ManagementDraftMessage(message.text, [
        for (final file in message.attachments)
          if (file.ready) file,
      ], message.project);

  void resetTranscriptState() {
    knownAnswers = null;
  }

  void suggest() {
    final id = _sessionId();
    final search = _findFiles;
    final names =
        id != null &&
        _status()['takesProject'] == true &&
        managementProjectCompletion(draft.value) != null;
    if (names && !namesProject) unawaited(loadProjects());
    namesProject = names;
    suggestions.update(
      draft.value,
      managementCommands(_status()['commands']),
      id == null || search == null ? null : (query) => search(id, query),
      projects: names ? projects : null,
    );
  }

  Future<void> loadProjects() async {
    try {
      final (rooms, _) = await _client().rooms();
      projects = [
        for (final room in rooms)
          if (room.projectId.isNotEmpty) (id: room.projectId, name: room.name),
      ];
      if (_mounted()) suggest();
    } catch (_) {
      // The name can still be written.
    }
  }

  void choose(ManagementSuggestion item) {
    final id = _sessionId();
    if ((suggestions.projectOf(item), id) case (final project?, final sid?)) {
      _setState(() => _memory().saveProject(sid, project));
      draft.value = suggestions.withoutName(draft.value);
      draftFocus.requestFocus();
      return;
    }
    draft.value = suggestions.choose(draft.value, item);
    draftFocus.requestFocus();
  }

  void setDraft(String id, ManagementDraftMessage message) {
    // What never left was not received either.
    _editorContext?.call()?.forget(id);
    _memory()
      ..saveDraft(id, _words(message.text))
      ..saveAttachments(id, message.attachments)
      ..saveProject(id, message.project);
    if (_sessionId() == id) _syncDraft(id);
  }

  /// A message that goes back into the composer loses what was attached to
  /// it. The next send takes what the editor shows by then.
  String _words(String sent) => managementSplitEditorContext(sent).words;

  void quote(String text) {
    final before = draft.text.trimRight();
    final quoted = chatCardWords(text)
        .trim()
        .split('\n')
        .map((line) => '> $line')
        .join('\n');
    final next = '${before.isEmpty ? '' : '$before\n\n'}$quoted\n\n';
    draft.value = TextEditingValue(
      text: next,
      selection: TextSelection.collapsed(offset: next.length),
    );
    draftFocus.requestFocus();
  }

  void startEditing(ManagementMessage message) {
    final id = _sessionId()!;
    _setState(() {
      editing = (
        message: message,
        aside:
            editing?.aside ??
            ManagementDraftMessage(
              draft.text,
              _memory().attachments(id),
              _memory().project(id),
            ),
      );
      setDraft(id, again(message));
    });
    draftFocus.requestFocus();
  }

  void stopEditing() {
    final current = editing;
    if (current == null) return;
    _setState(() {
      editing = null;
      setDraft(_sessionId()!, current.aside);
    });
  }

  /// Takes the edited message and everything after it back, then sends the
  /// new version. Without both, the text stays in the composer.
  void submitEdit(String id, ManagementDraftMessage message) {
    final current = editing!;
    final revision = _record()!['revision'] as int;
    unawaited(
      _run(() async {
        var handedOver = false;
        try {
          final nextView = await _client().rewind(
            id: id,
            revision: revision,
            place: current.message.place!,
          );
          if (!_mounted() || _sessionId() != id) return;
          final rec = managementJson(nextView['record']);
          _memory().observeEpoch(id, rec['historyEpoch'] as int? ?? 0);
          _forgetTranscript();
          final page = await _client().history(id);
          if (!_mounted() || _sessionId() != id) return;
          final sessionCache = _memory().cache(id)..appendTail(page);
          _setState(() {
            editing = null;
            _applyLiveView(true);
            _setPreparedId(null);
            _setPreparing(null);
            _memory().setOutgoing(
              id,
              ManagementOutgoing(
                message.text,
                sessionCache.messages,
                message.attachments,
                message.project,
              ),
            );
          });
          // Store view/status via callback through a dedicated setter.
          _updateViewStatus(nextView, managementJson(nextView['live']));
          _resetPlaceForFollow();
          _scrollToLatest(id, _selectionEpoch());
          handedOver = await deliver(id, message);
          if (handedOver &&
              _memory().draft(id).isEmpty &&
              _memory().attachments(id).isEmpty &&
              _memory().project(id) == null) {
            setDraft(id, current.aside);
          }
        } finally {
          if (!handedOver) giveBack(id, message);
        }
      }),
    );
  }

  late void Function(ManagementJson view, ManagementJson status)
  _updateViewStatus;

  void bindViewStatusUpdater(
    void Function(ManagementJson view, ManagementJson status) updater,
  ) {
    _updateViewStatus = updater;
  }

  /// Continues in a new chat, before [message] of the person with its text in
  /// the composer, or after an answer.
  Future<void> fork(
    ManagementMessage message,
    String Function(String truncatedTitle) formatTitle,
  ) async {
    final id = _sessionId()!;
    final own = message.kind == 'user';
    final messages = _cache()!.messages;
    final at = messages.indexWhere((m) => m.key == message.key);
    if (at < 0) return;
    final next = own
        ? message
        : messages.skip(at).where((m) => m.startsTurn).firstOrNull;
    final title = formatTitle(
      (_record()!['title'] as String).characters.take(100).toString(),
    );
    final target = const Uuid().v4();
    await _client().fork(
      source: id,
      id: target,
      title: title,
      before: next?.place,
    );
    if (own) {
      _memory()
        ..saveDraft(target, message.text)
        ..saveAttachments(target, again(message).attachments)
        ..saveProject(target, message.project);
    }
    if (!_mounted()) return;
    _onListDirty();
    _onForkOpened(target, title);
  }

  /// Sends a queued message first. A running turn is stopped for it.
  void sendNow(String id, int index) {
    final queue = _memory().queue(id);
    if (index >= queue.items.length) return;
    final activeScope = _scope();
    final activeTurn = _turn();
    if (canSubmitDraft) {
      queue.moveToFront(index);
      resumeQueue(id);
      return;
    }
    if (activeScope == null || activeTurn == null || !_fresh() || _busy()) {
      return;
    }
    _setState(() {
      queue
        ..moveToFront(index)
        ..paused = false
        ..interrupting = true;
    });
    unawaited(
      _run(() async {
        try {
          await _client().cancel(activeScope, activeTurn);
        } catch (_) {
          // The turn may just have ended. The message is next either way.
        }
      }),
    );
  }

  /// Returns whether the message was handed to the Host.
  Future<bool> send(
    ManagementScope scope,
    ManagementDraftMessage message,
  ) async {
    if (!_canControl() ||
        !_fresh() ||
        _configPending() ||
        _sessionId() != scope.sessionId ||
        _generation() != scope.generation) {
      return false;
    }
    final pending = _memory().beginPrompt(scope, message.text);
    if (pending == null) return false;
    try {
      final reply = await _client().prompt(
        scope,
        message.text,
        message.attachments,
        message.project?.id,
      );
      if (reply['accepted'] != true) {
        throw const FormatException('Prompt admission was not confirmed');
      }
      _memory().finishPrompt(pending, accepted: true);
      _memory().outgoing(scope.sessionId)?.acceptedAt = DateTime.now();
      if (_mounted() && _sessionId() == scope.sessionId) _markForceFollow();
      return true;
    } catch (_) {
      _memory().finishPrompt(pending, accepted: false);
      rethrow;
    }
  }

  bool get canSubmitDraft {
    final rec = _record();
    final id = _sessionId();
    return !_busy() &&
        _canControl() &&
        _fresh() &&
        !_configPending() &&
        id != null &&
        rec != null &&
        rec['archived'] != true &&
        _memory().pendingPrompt(id) == null &&
        ((_phase() == 'ready' && _scope() != null) ||
            (_phase() == 'starting' && _generation() != null) ||
            (['stopped', 'failed', 'stopping'].contains(_phase()) &&
                _view()['recoveryRequired'] != true &&
                (rec['launchAttempted'] != true ||
                    _view()['canResume'] == true)));
  }

  bool get canSendNow =>
      editing == null &&
      _canControl() &&
      !_busy() &&
      _fresh() &&
      _phase() != 'cancelling';

  /// Opens the Agent as soon as someone is about to write, so models are
  /// listed and the first reply is quick. Browsing alone opens nothing.
  void prepareAgent() {
    final id = _sessionId();
    if (!draftFocus.hasFocus ||
        id == null ||
        _preparedId() == id ||
        _phase() != 'stopped' ||
        !canSubmitDraft) {
      return;
    }
    _setPreparedId(id);
    // Best effort. Sending starts the Agent itself and reports problems.
    final pendingStart = _client()
        .start(id)
        .then<String?>(
          (started) => started['managementSessionId'] == id
              ? started['generation'] as String?
              : null,
          onError: (Object _) => null,
        );
    _setPreparing(pendingStart);
    unawaited(
      pendingStart.then((_) {
        if (!_disposed()) unawaited(_refresh());
      }),
    );
  }

  /// Whether a message can wait for the Agent instead of going out now.
  bool get canQueueDraft {
    final id = _sessionId();
    final rec = _record();
    return id != null &&
        rec != null &&
        rec['archived'] != true &&
        _canControl() &&
        (_fresh() || _settling() || _memory().outgoing(id) != null) &&
        _memory().pendingPrompt(id)?.uncertain != true &&
        (_working() ||
            _phase() == 'starting' ||
            _memory().outgoing(id) != null ||
            !_memory().queue(id).isEmpty);
  }

  void submitDraft() {
    final id = _sessionId();
    final text = draft.text;
    if (id == null ||
        (text.trim().isEmpty && attached.isEmpty) ||
        // A phone keyboard keeps the last word open until something else is
        // tapped, so there Send itself means that the word is finished.
        (!_touch() &&
            draft.value.composing.isValid &&
            !draft.value.composing.isCollapsed)) {
      return;
    }
    final queue = _memory().queue(id);
    final currentEdit = editing;
    final now =
        canSubmitDraft &&
        (currentEdit != null || queue.isEmpty || queue.paused);
    if (!now && (currentEdit != null || !canQueueDraft)) return;
    final source = _editorContext?.call();
    final message = ManagementDraftMessage(
      source?.compose(
            text,
            // Only a running Agent is known to keep what it was sent. One that
            // is started again gets the text again.
            conversation:
                const {'ready', 'queued', 'running'}.contains(_phase())
                ? '$id:${_generation()}'
                : null,
          ) ??
          text,
      attached,
      _memory().project(id),
    );
    if (utf8.encode(message.text).length > 65536) {
      _setState(() => _onError('Prompt exceeds the 64 KiB limit.'));
      return;
    }
    if (!now && queue.isFull) {
      _setState(
        () => _onError(
          'The queue is full. Wait for a turn to end or delete a queued message.',
        ),
      );
      return;
    }
    recall.reset();
    suggestions.clear();
    setDraft(id, const ManagementDraftMessage(''));
    // The keyboard would cover half of the answer.
    if (_touch()) draftFocus.unfocus();
    if (currentEdit != null) {
      submitEdit(id, message);
    } else if (now) {
      queue.paused = false;
      submitMessage(id, message);
    } else {
      _setState(() => queue.add(message));
      unawaited(handOver(id));
    }
  }

  /// Shows the message at once and hands it to the Agent. A message that was
  /// not handed over comes back to the composer.
  void submitMessage(String id, ManagementDraftMessage message) {
    _memory().setOutgoing(
      id,
      ManagementOutgoing(
        message.text,
        _cache()!.messages,
        message.attachments,
        message.project,
      ),
    );
    _resetPlaceForFollow();
    unawaited(
      _run(() async {
        var handedOver = false;
        try {
          handedOver = await deliver(id, message);
        } finally {
          if (!handedOver) giveBack(id, message);
        }
      }),
    );
    _scrollToLatest(id, _selectionEpoch());
  }

  void giveBack(String id, ManagementDraftMessage message) {
    _editorContext?.call()?.forget(id);
    _memory().setOutgoing(id, null);
    if (_memory().draft(id).isEmpty &&
        _memory().attachments(id).isEmpty &&
        _memory().project(id) == null) {
      if (_disposed()) {
        _memory()
          ..saveDraft(id, _words(message.text))
          ..saveAttachments(id, message.attachments)
          ..saveProject(id, message.project);
      } else {
        setDraft(id, message);
      }
    } else {
      _memory().queue(id).restore(message);
    }
  }

  /// Gives a working Agent what waits here, when it takes that. It decides
  /// itself when it reads a message.
  Future<void> handOver(String id) async {
    if (_handingOver) return;
    _handingOver = true;
    final epoch = _selectionEpoch();
    final queue = _memory().queue(id);
    try {
      while (_isCurrent(id, epoch) &&
          _canControl() &&
          _phase() == 'running' &&
          _status()['takesMore'] == true) {
        final activeScope = _scope();
        final message = activeScope == null ? null : queue.takeForNow();
        if (message == null) return;
        try {
          final files = [
            for (final file in message.attachments)
              file.ready
                  ? file
                  : await _client().upload(id, const Uuid().v4(), file),
          ];
          await _client().promptMeanwhile(
            activeScope!,
            message.text,
            files,
            message.project?.id,
          );
          _onListDirty();
        } catch (error) {
          // Without an answer it may have arrived, so nobody sends it again
          // but the user.
          queue.restore(message, pause: managementHostReason(error) == null);
          return;
        } finally {
          if (_mounted()) _setState(() {});
        }
      }
    } finally {
      _handingOver = false;
    }
  }

  void sendNextQueued(String id) {
    final queue = _memory().queue(id);
    unawaited(handOver(id));
    if (editing != null) return;
    if (queue.isEmpty || queue.paused || _memory().outgoing(id) != null) return;
    if (_phase() == 'failed' || _phase() == 'stopped') {
      _setState(() => queue.paused = true);
      return;
    }
    final sessionCache = _memory().cache(id);
    if (_phase() != 'ready' ||
        !canSubmitDraft ||
        !_historyCaughtUp() ||
        sessionCache.liveCursor < (_status()['latestCursor'] as int? ?? 0)) {
      return;
    }
    final ended = sessionCache.messages
        .where((m) => m.turnEnd != null)
        .lastOrNull;
    if (ended != null && ended.turnEnd != 'end_turn' && !queue.interrupting) {
      _setState(() => queue.paused = true);
      return;
    }
    submitMessage(id, queue.removeAt(0));
  }

  void resumeQueue(String id) {
    final queue = _memory().queue(id);
    if (queue.isEmpty || !canSubmitDraft) return;
    queue.paused = false;
    submitMessage(id, queue.removeAt(0));
  }

  /// Marks answers that arrive while the chat is open, so they are revealed at
  /// an even pace. Saved history is simply there.
  void noticeAnswers(
    List<ManagementMessage> messages,
    Map<String, int> revealed,
  ) {
    final keys = {
      for (final message in messages)
        if (message.kind == 'assistant') ?message.key,
    };
    final known = knownAnswers;
    if (known != null) {
      for (final key in keys) {
        if (!known.contains(key)) revealed[key] = 0;
      }
    }
    knownAnswers = keys;
  }

  void trackTurn() {
    final currentTurn = _turn();
    final elapsed = _status()['turnElapsedMs'];
    if (currentTurn == null || elapsed is! int) {
      turnStarted = null;
    } else if (turnStarted?.turn != currentTurn) {
      turnStarted = (
        turn: currentTurn,
        at: DateTime.now().subtract(Duration(milliseconds: elapsed)),
      );
    }
  }

  KeyEventResult recallStep(int step) =>
      recall.step(
        draft,
        step,
        () => [
          for (final message
              in _cache()?.messages ?? const <ManagementMessage>[])
            if (message.kind == 'user') message.text,
          if (_memory().outgoing(_sessionId() ?? '')?.text case final sent?)
            managementWordsOnly(sent),
        ],
      )
      ? KeyEventResult.handled
      : KeyEventResult.ignored;

  /// What the Agent expects next. It stands faintly in the empty composer.
  String? nextMessage(String id) {
    final text = _status()['suggestion'];
    return text is String &&
            text.isNotEmpty &&
            draft.text.isEmpty &&
            attached.isEmpty &&
            editing == null &&
            _phase() == 'ready' &&
            canSubmitDraft &&
            _memory().outgoing(id) == null &&
            _memory().queue(id).isEmpty
        ? text
        : null;
  }

  bool takeNextMessage(String id) {
    final text = nextMessage(id);
    if (text == null) return false;
    managementWriteNextMessage(draft, text);
    return true;
  }

  void insertNewLine(
    void Function(TextEditingValue Function(TextEditingValue)) edit,
  ) => edit((value) {
    final selection = value.selection.isValid
        ? value.selection
        : TextSelection.collapsed(offset: value.text.length);
    return TextEditingValue(
      text: value.text.replaceRange(selection.start, selection.end, '\n'),
      selection: TextSelection.collapsed(offset: selection.start + 1),
    );
  });

  /// Sends what is written before the running turn is over. With an empty
  /// composer it is the first message that waits.
  void interruptAndSend() {
    final id = _sessionId();
    if (id == null || !_working()) {
      submitDraft();
      return;
    }
    if (!canSendNow) return;
    final queue = _memory().queue(id);
    final waiting = queue.items.length;
    if (draft.text.trim().isEmpty && attached.isEmpty) {
      if (waiting > 0) sendNow(id, 0);
      return;
    }
    submitDraft();
    if (queue.items.length > waiting) sendNow(id, waiting);
  }

  Future<bool> deliver(String id, ManagementDraftMessage draftMessage) async {
    final epoch = _selectionEpoch();
    final files = [
      for (final file in draftMessage.attachments)
        file.ready ? file : await _client().upload(id, const Uuid().v4(), file),
    ];
    if (!_isCurrent(id, epoch) || !_canControl()) return false;
    final message = ManagementDraftMessage(
      draftMessage.text,
      files,
      draftMessage.project,
    );
    // A send is explicitly tied to this session, this text and the
    // generation returned by Start (or the already starting adapter).
    if (_phase() == 'ready') {
      final activeScope = _scope();
      return activeScope != null && await send(activeScope, message);
    }
    var activeGeneration = _generation();
    final deadline = DateTime.now().add(const Duration(seconds: 60));
    // A message sent while the Agent is already being opened joins that
    // start. A second one would be refused.
    final pendingStart = _phase() == 'stopped' ? _preparing() : null;
    final prepared = pendingStart == null ? null : await pendingStart;
    if (!_isCurrent(id, epoch) || !_canControl()) return false;
    if (prepared != null) {
      activeGeneration = prepared;
    } else if (_phase() != 'starting') {
      // An idle adapter may be closing right now. Its conversation is
      // loaded again as soon as that finishes.
      var closing = _phase() == 'stopping';
      while (closing && DateTime.now().isBefore(deadline)) {
        await Future<void>.delayed(const Duration(milliseconds: 450));
        if (!_isCurrent(id, epoch) || !_canControl()) return false;
        final nextView = await _client().status(id);
        closing = managementJson(nextView['live'])['phase'] == 'stopping';
      }
      if (!_isCurrent(id, epoch) || !_canControl()) return false;
      final started = await _client().start(id);
      if (!_isCurrent(id, epoch) || !_canControl()) return false;
      if (started['managementSessionId'] != id ||
          started['generation'] is! String) {
        throw const FormatException('Management start identity mismatch');
      }
      activeGeneration = started['generation'] as String;
    }
    while (DateTime.now().isBefore(deadline)) {
      if (!_isCurrent(id, epoch) || !_canControl()) return false;
      final nextView = await _client().status(id);
      if (!_isCurrent(id, epoch) || !_canControl()) return false;
      final rec = managementJson(nextView['record']);
      final live = managementJson(nextView['live']);
      if (rec['id'] != id ||
          live['managementSessionId'] != id ||
          live['generation'] != activeGeneration ||
          rec['archived'] == true) {
        throw const FormatException('Management start scope changed');
      }
      _setState(() {
        _updateViewStatus(nextView, live);
        _applyLiveView(true);
      });
      if (live['phase'] == 'ready') {
        return send(ManagementScope(id, activeGeneration!), message);
      }
      if (live['phase'] != 'starting') {
        throw StateError('Management Agent did not become ready');
      }
      await Future<void>.delayed(const Duration(milliseconds: 250));
    }
    throw TimeoutException('Management Agent startup timed out');
  }
}
