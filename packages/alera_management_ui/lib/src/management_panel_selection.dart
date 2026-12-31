// An extension of the State calls setState for it.
// ignore_for_file: invalid_use_of_protected_member

part of '../alera_management_ui.dart';

extension _PanelSelection on _ManagementAgentPanelState {
  void _onSessionChanged(String? id) {
    if (!mounted || _disposed || !_canRead) return;
    _sync.noteListChange();
    if (id != null && id != _sessionId) return;
    if (_refreshing || _loadingOlder || _busy) {
      _refreshAgain = true;
      return;
    }
    _sync.cancelPolling();
    unawaited(_refresh());
  }

  /// A phone learns them together with its access.
  Future<List<String>> _phoneAgents() async => managementAgentsInOrder(
    (widget.mobileAccess?['providers'] as List? ?? const [])
        .whereType<String>(),
    widget.mobileAccess?['defaultProvider'],
  );

  bool get _inRoom => _rooms?.project != null && _rooms!.supported;

  /// Conversations that wait for the user, without the one on screen.
  Map<String, ({int pending, int results})> get _waiting => {
    for (final MapEntry(:key, :value)
        in (widget.attention?.waiting ?? const {}).entries)
      if (_inRoom || key != _sessionId) key: value,
  };

  void _attend() {
    if (_sessionId case final id? when !_inRoom) {
      widget.attention?.acknowledge(id);
    }
  }

  /// Empty for all projects. Null goes back to the chat.
  void _openRoom(String? id) {
    if (_rooms == null) return;
    _place.remember();
    if (_single) return widget.onChoose!(null, '');
    _memory.selectedRoom = id;
    _rooms!.open(id);
    if (id == null) _place.restoring = true;
    if (_showSessions) _toggleSessionList();
    if (id == null) _restoreScroll();
    // Out of sight, the dock may take the conversation.
    if (id != null && widget.page) {
      _select(null, refresh: false, chosen: false);
    }
  }

  /// Opening a chat on purpose is a request to write in it.
  void _focusComposer() {
    if (_mobile) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _draftFocus.requestFocus();
    });
  }

  void _syncDraft(String id) {
    final draft = _memory.draft(id);
    if (_draft.text != draft) {
      _draft.value = TextEditingValue(
        text: draft,
        selection: TextSelection.collapsed(offset: draft.length),
      );
    }
  }

  /// Another conversation is never chosen for a page that shows only one.
  bool get _gone =>
      _single &&
      _listLoaded &&
      !_sessions.any(
        (row) => managementJson(row['record'])['id'] == widget.onlySessionId,
      );

  String? _firstSession(List<ManagementJson> sessions) => sessions
      .map((row) => managementJson(row['record'])['id'])
      .whereType<String>()
      .where((id) => !widget.sessionsElsewhere.contains(id))
      .firstOrNull;

  /// [chosen] is false when only the list changed. Nobody asked to leave the
  /// group chat then.
  void _select(String? id, {bool refresh = true, bool chosen = true}) {
    if (widget.onChoose case final choose?
        when chosen && id != null && id != widget.onlySessionId) {
      _place.remember();
      final row = _sessions
          .where((row) => managementJson(row['record'])['id'] == id)
          .firstOrNull;
      return choose(id, row == null ? '' : managementChatName(context, row));
    }
    if (_single && id != widget.onlySessionId) return;
    if (id != null && widget.sessionsElsewhere.contains(id)) {
      if (_showSessions) _toggleSessionList();
      widget.onShowElsewhere?.call(id);
      return;
    }
    if (chosen && id != null) widget.onChosen?.call(id);
    if (chosen && _inRoom) _openRoom(null);
    if (_sessionId == id) {
      // Another panel may have shown it behind the group chat.
      if (id != null) _syncDraft(id);
      if (chosen && _showSessions) _toggleSessionList();
      return;
    }
    _place.remember();
    _stopEditing();
    setState(() {
      _finding = false;
      _found = null;
      _place.stopShowing();
      _toolDetails.clear();
      _place.railCurrent.value = null;
      _sessionId = id;
      _attend();
      _preparedId = null;
      _preparing = null;
      if (chosen) {
        _showSessions = false;
        _search.clear();
      }
      _showReceiptArchive = false;
      _memory.selectedId = id;
      _selectionEpoch++;
      _status = {};
      _view = {};
      _fresh = false;
      _error = null;
      _syncWarning = null;
      _rows = const [];
      _tailMessage = null;
      _tailSessionId = null;
      _sync.lastHistory = null;
      _sync.lastSavedCursor = null;
      _historyCaughtUp = false;
      _place.restoring = true;
      _forceFollow = _held = false;
      _unreadFrom = _leftAt = null;
      _place.userScrolling = false;
      _draftController.knownAnswers = null;
      _revealed.clear();
      _recall.reset();
      _draftController.turnStarted = null;
      final draft = id == null ? '' : _memory.draft(id);
      _draft.value = TextEditingValue(
        text: draft,
        selection: TextSelection.collapsed(offset: draft.length),
      );
    });
    _restoreScroll();
    if (refresh) unawaited(_refresh());
  }

  void _toggleSessionList() {
    if (!_showSessions) _place.remember();
    setState(() {
      _showSessions = !_showSessions;
      _waitedFirst = _showSessions ? _waiting.keys.toSet() : const {};
      _showReceiptArchive = false;
      if (!_showSessions) {
        _search.clear();
        _place.restoring = true;
      }
    });
    if (!_showSessions) _restoreScroll();
  }
}
