part of '../alera_management_ui.dart';

extension _PanelReading on _ManagementAgentPanelState {
  /// Whether someone can see the messages of the chat.
  bool get _reads =>
      _onScreen &&
      _uncovered &&
      widget.active &&
      !_inRoom &&
      !_showSessions &&
      !_settings &&
      !_showReceiptArchive;

  /// Out of view the end is not followed, so what comes in the meantime starts
  /// below what was seen last.
  void _attendPlace() {
    final reads = _reads;
    if (reads == _wasRead) return;
    _wasRead = reads;
    if (reads) {
      if (_held) unawaited(_refresh());
    } else if (_place.following && _sessionId != null) {
      _held = true;
    }
  }

  /// Remembers what is on screen after the next frame.
  void _look() {
    if (_looking) return;
    _looking = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _looking = false;
      _seePlace();
    });
  }

  void _seePlace() {
    if (mounted) _attendPlace();
    final (id, messages) = (_sessionId, _cache?.messages);
    if (!mounted ||
        _place.restoring ||
        _held ||
        !_reads ||
        id == null ||
        messages == null ||
        messages.isEmpty) {
      return;
    }
    final top = _place.topRow;
    if (top == null) return;
    final row = _place.rowKeys.indexOf(top.id);
    if (row < 0 || row >= _rows.length || _rows[row].start >= messages.length) {
      return;
    }
    final last = messages.last;
    if ((messages[_rows[row].start].key, last.key) case (
      final message?,
      final key?,
    )) {
      _memory.places.setChat(id, (
        message: message,
        bottom: top.bottom,
        last: key,
        length: last.text.length,
        ended: _place.following,
      ));
    }
  }

  /// Once all that is new was read: follows the end again when there is
  /// nothing, and stays at what was seen last otherwise.
  void _settleHeld() {
    final id = _sessionId;
    if (!_held || !_reads || id == null || !_historyCaughtUp) return;
    final messages = _cache?.messages ?? const <ManagementMessage>[];
    final place = _memory.places.chat(id);
    final at = place == null
        ? -1
        : messages.indexWhere((message) => message.key == place.last);
    final more = at >= 0 && at < messages.length - 1;
    // The person asked from the editor and comes here for the answer.
    final asked = messages.lastIndexWhere((message) => message.kind == 'user');
    final fromEditor =
        asked >= 0 && messages[asked].text.contains('alera-edit:');
    if (fromEditor ||
        !more && (at < 0 || messages[at].text.length <= (place?.length ?? 0))) {
      _place.setFollowing(true);
      return _scrollToLatest(id, _selectionEpoch);
    }
    setState(() {
      _place.setFollowing(false);
      _leftAt = place!.last;
      _unreadFrom = more ? messages[at + 1].key : null;
    });
    _place.updateJump();
  }

  /// The message of the person whose turn has this row.
  String? _railKeyOf(int row) {
    final messages = _cache?.messages;
    if (messages == null || row >= _rows.length) return null;
    final last = _rows[row].end.clamp(0, messages.length);
    for (var i = last - 1; i >= 0; i--) {
      if (messages[i].kind == 'user') return messages[i].key;
    }
    return null;
  }

  /// Shows what was on screen last, or the end when that is not known. While
  /// the messages are not loaded this waits for the next refresh.
  void _restoreScroll() {
    final id = _sessionId;
    if (id == null) return;
    final epoch = _selectionEpoch;
    final cache = _memory.cache(id);
    if (!_memory.places.isReady ||
        !cache.historyLoaded && cache.messages.isEmpty) {
      return;
    }
    final place = _memory.places.chat(id);
    final at = place == null
        ? -1
        : cache.messages.indexWhere((message) => message.key == place.message);
    if (at < 0) {
      _held = false;
      _memory.saveFollowsEnd(id, true);
      return _place.restore(null, ready: () => _isCurrent(id, epoch));
    }
    setState(() {
      // The rows are built from there on, however far up it is.
      _memory
        ..saveHistoryOrigin(id, place!.message)
        ..saveFollowsEnd(id, place.ended);
      _held = place.ended;
      _leftAt ??= place.last;
    });
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!_isCurrent(id, epoch) || !_place.restoring) return;
      final row = _rows.indexWhere((row) => row.end > at);
      if (row < 0 || row >= _place.rowKeys.length) return;
      _place.placeAt(
        _place.rowKeys[row],
        place!.bottom,
        start: 0,
        still: () => _isCurrent(id, epoch),
        onThere: () {
          _place.updateJump();
          _settleHeld();
          _look();
        },
      );
    });
  }

  void _scrollToLatest(String id, int epoch) =>
      _place.scrollToLatest(() => _isCurrent(id, epoch));
}
